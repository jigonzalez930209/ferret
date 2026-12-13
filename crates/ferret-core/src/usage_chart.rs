//! Pure geometric layouts for disk-usage visualizations:
//! - Concentric rings (Baobab-style sunburst)
//! - Icicle / flame cascade
//! - Packed proportional bubbles
use std::f32::consts::{FRAC_PI_2, TAU};

use crate::treemap::Cell;

/// A hierarchical node for multi-level charts (`sunburst_layout`, `icicle_layout`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub id: usize,
    pub value: u64,
    pub children: Vec<TreeNode>,
}

/// One angular sector of a concentric ring chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcSector {
    pub id: usize,
    /// 0-based ring index (0 = innermost ring outside the center hub).
    pub depth: usize,
    pub inner_r: f32,
    pub outer_r: f32,
    pub start_angle: f32,
    pub end_angle: f32,
}

/// Computes concentric ring sectors from `nodes`, starting at 12 o'clock (`-PI/2`) clockwise.
pub fn sunburst_layout(
    nodes: &[TreeNode],
    total: u64,
    inner_radius: f32,
    ring_thickness: f32,
    max_depth: usize,
    min_angle: f32,
) -> Vec<ArcSector> {
    let mut out = Vec::new();
    if total == 0 || ring_thickness <= 0.0 || max_depth == 0 {
        return out;
    }
    let ctx = SunburstCtx {
        inner_radius,
        ring_thickness,
        max_depth,
        min_angle: min_angle.max(0.001),
    };
    sunburst_recurse(nodes, total, -FRAC_PI_2, TAU, 0, &ctx, &mut out);
    out
}

struct SunburstCtx {
    inner_radius: f32,
    ring_thickness: f32,
    max_depth: usize,
    min_angle: f32,
}

fn sunburst_recurse(
    nodes: &[TreeNode],
    parent_total: u64,
    start: f32,
    span: f32,
    depth: usize,
    ctx: &SunburstCtx,
    out: &mut Vec<ArcSector>,
) {
    if depth >= ctx.max_depth || parent_total == 0 || span < ctx.min_angle {
        return;
    }
    let inner_r = ctx.inner_radius + depth as f32 * ctx.ring_thickness;
    let outer_r = inner_r + ctx.ring_thickness;
    let mut cursor = start;
    for node in nodes {
        if node.value == 0 {
            continue;
        }
        let frac = (node.value as f64 / parent_total as f64).clamp(0.0, 1.0) as f32;
        let angle = (span * frac).min(start + span - cursor);
        if angle < ctx.min_angle {
            continue;
        }
        out.push(ArcSector {
            id: node.id,
            depth,
            inner_r,
            outer_r,
            start_angle: cursor,
            end_angle: cursor + angle,
        });
        if !node.children.is_empty() {
            sunburst_recurse(&node.children, node.value, cursor, angle, depth + 1, ctx, out);
        }
        cursor += angle;
    }
}

/// Returns `true` if `(px, py)` lies inside `sector` centered at `(cx, cy)`.
pub fn hit_test_arc(px: f32, py: f32, cx: f32, cy: f32, sector: &ArcSector) -> bool {
    let dx = px - cx;
    let dy = py - cy;
    let r2 = dx * dx + dy * dy;
    if r2 < sector.inner_r * sector.inner_r || r2 > sector.outer_r * sector.outer_r {
        return false;
    }
    let mut a = dy.atan2(dx);
    while a < sector.start_angle {
        a += TAU;
    }
    while a >= sector.start_angle + TAU {
        a -= TAU;
    }
    a <= sector.end_angle
}

/// Returns polygon vertices `[x, y]` tracing `sector` (outer arc forward, inner arc backward).
pub fn arc_polygon_points(cx: f32, cy: f32, sector: &ArcSector, max_step_rad: f32) -> Vec<[f32; 2]> {
    let span = (sector.end_angle - sector.start_angle).max(0.0);
    let steps = ((span / max_step_rad.max(0.02)).ceil() as usize).clamp(2, 96);
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    for i in 0..=steps {
        let a = sector.start_angle + span * (i as f32 / steps as f32);
        let (sin, cos) = a.sin_cos();
        pts.push([cx + sector.outer_r * cos, cy + sector.outer_r * sin]);
    }
    for i in (0..=steps).rev() {
        let a = sector.start_angle + span * (i as f32 / steps as f32);
        let (sin, cos) = a.sin_cos();
        pts.push([cx + sector.inner_r * cos, cy + sector.inner_r * sin]);
    }
    pts
}

/// One horizontal bar in an icicle / flame cascade chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IcicleBar {
    pub id: usize,
    pub depth: usize,
    pub cell: Cell,
}

/// Computes horizontal layered icicle bars inside `area` (top-down by `depth`).
pub fn icicle_layout(
    nodes: &[TreeNode],
    total: u64,
    area: Cell,
    row_height: f32,
    max_depth: usize,
    min_width: f32,
) -> Vec<IcicleBar> {
    let mut out = Vec::new();
    if total == 0 || area.w <= 0.0 || area.h <= 0.0 || row_height <= 0.0 || max_depth == 0 {
        return out;
    }
    let ctx = IcicleCtx {
        top_y: area.y,
        bottom_y: area.y + area.h,
        row_height,
        max_depth,
        min_width: min_width.max(0.5),
    };
    icicle_recurse(nodes, total, area.x, area.w, 0, &ctx, &mut out);
    out
}

struct IcicleCtx {
    top_y: f32,
    bottom_y: f32,
    row_height: f32,
    max_depth: usize,
    min_width: f32,
}

fn icicle_recurse(
    nodes: &[TreeNode],
    parent_total: u64,
    start_x: f32,
    span_w: f32,
    depth: usize,
    ctx: &IcicleCtx,
    out: &mut Vec<IcicleBar>,
) {
    if depth >= ctx.max_depth || parent_total == 0 || span_w < ctx.min_width {
        return;
    }
    let y = ctx.top_y + depth as f32 * ctx.row_height;
    let h = ctx.row_height.min(ctx.bottom_y - y);
    if h <= 1.0 {
        return;
    }
    let mut cursor = start_x;
    for node in nodes {
        if node.value == 0 {
            continue;
        }
        let frac = (node.value as f64 / parent_total as f64).clamp(0.0, 1.0) as f32;
        let w = (span_w * frac).min(start_x + span_w - cursor);
        if w < ctx.min_width {
            continue;
        }
        out.push(IcicleBar {
            id: node.id,
            depth,
            cell: Cell { x: cursor, y, w, h },
        });
        if !node.children.is_empty() {
            icicle_recurse(&node.children, node.value, cursor, w, depth + 1, ctx, out);
        }
        cursor += w;
    }
}

/// One packed circle in input order (`r == 0.0` for non-positive values).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bubble {
    pub id: usize,
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

/// Packs proportional circles (area ∝ `values[i]`) inside `area` without overlap.
pub fn pack_bubbles(values: &[f64], area: Cell, padding: f32) -> Vec<Bubble> {
    let mut out: Vec<Bubble> = (0..values.len())
        .map(|id| Bubble {
            id,
            ..Bubble::default()
        })
        .collect();
    let avail_w = (area.w - padding * 2.0).max(0.0);
    let avail_h = (area.h - padding * 2.0).max(0.0);
    if avail_w <= 1.0 || avail_h <= 1.0 {
        return out;
    }

    let mut order: Vec<(usize, f64)> = values
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, v)| v.is_finite() && *v > 0.0)
        .map(|(i, v)| (i, v.sqrt()))
        .collect();
    if order.is_empty() {
        return out;
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let gap = order[0].1 * 0.02;
    let mut placed: Vec<(usize, f64, f64, f64)> = Vec::with_capacity(order.len());

    for (k, &(orig_idx, r)) in order.iter().enumerate() {
        if k == 0 {
            placed.push((orig_idx, 0.0, 0.0, r));
            continue;
        }
        if k == 1 {
            placed.push((orig_idx, placed[0].3 + r + gap, 0.0, r));
            continue;
        }
        let mut best: Option<(f64, f64, f64)> = None;
        for i in 0..placed.len() {
            for j in (i + 1)..placed.len() {
                let (_, x1, y1, r1) = placed[i];
                let (_, x2, y2, r2) = placed[j];
                let d1 = r1 + r + gap;
                let d2 = r2 + r + gap;
                for (cx, cy) in tangent_candidates(x1, y1, d1, x2, y2, d2) {
                    if !overlaps_any(cx, cy, r + gap * 0.5, &placed) {
                        let dist2 = cx * cx + cy * cy;
                        if best.is_none_or(|(_, _, bd2)| dist2 < bd2) {
                            best = Some((cx, cy, dist2));
                        }
                    }
                }
            }
        }
        let (cx, cy) = match best {
            Some((cx, cy, _)) => (cx, cy),
            None => spiral_fallback(r, gap, &placed),
        };
        placed.push((orig_idx, cx, cy, r));
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(_, x, y, r) in &placed {
        min_x = min_x.min(x - r);
        max_x = max_x.max(x + r);
        min_y = min_y.min(y - r);
        max_y = max_y.max(y + r);
    }
    let span_x = (max_x - min_x).max(1e-6);
    let span_y = (max_y - min_y).max(1e-6);
    let scale = (f64::from(avail_w) / span_x).min(f64::from(avail_h) / span_y);
    let mid_x = (min_x + max_x) * 0.5;
    let mid_y = (min_y + max_y) * 0.5;
    let target_cx = f64::from(area.x) + f64::from(area.w) * 0.5;
    let target_cy = f64::from(area.y) + f64::from(area.h) * 0.5;

    for (orig_idx, x, y, r) in placed {
        if let Some(slot) = out.get_mut(orig_idx) {
            slot.x = (target_cx + (x - mid_x) * scale) as f32;
            slot.y = (target_cy + (y - mid_y) * scale) as f32;
            slot.r = (r * scale).max(0.0) as f32;
        }
    }
    out
}

fn tangent_candidates(x1: f64, y1: f64, d1: f64, x2: f64, y2: f64, d2: f64) -> [(f64, f64); 2] {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist <= 1e-9 || dist > d1 + d2 || dist < (d1 - d2).abs() {
        return [(f64::NAN, f64::NAN), (f64::NAN, f64::NAN)];
    }
    let a = (d1 * d1 - d2 * d2 + dist * dist) / (2.0 * dist);
    let h2 = (d1 * d1 - a * a).max(0.0);
    let h = h2.sqrt();
    let xm = x1 + a * dx / dist;
    let ym = y1 + a * dy / dist;
    let rx = -dy * (h / dist);
    let ry = dx * (h / dist);
    [(xm + rx, ym + ry), (xm - rx, ym - ry)]
}

fn overlaps_any(cx: f64, cy: f64, r: f64, placed: &[(usize, f64, f64, f64)]) -> bool {
    if !cx.is_finite() || !cy.is_finite() {
        return true;
    }
    placed.iter().any(|&(_, px, py, pr)| {
        let dx = cx - px;
        let dy = cy - py;
        let min_d = r + pr;
        dx * dx + dy * dy < min_d * min_d - 1e-6
    })
}

fn spiral_fallback(r: f64, gap: f64, placed: &[(usize, f64, f64, f64)]) -> (f64, f64) {
    let step = (r + gap).max(1.0);
    for k in 1..4000 {
        let angle = k as f64 * 0.35;
        let rad = step * (k as f64).sqrt() * 0.45;
        let cx = rad * angle.cos();
        let cy = rad * angle.sin();
        if !overlaps_any(cx, cy, r + gap * 0.5, placed) {
            return (cx, cy);
        }
    }
    (0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tree() -> Vec<TreeNode> {
        vec![
            TreeNode {
                id: 0,
                value: 600,
                children: vec![
                    TreeNode {
                        id: 10,
                        value: 400,
                        children: vec![TreeNode {
                            id: 100,
                            value: 300,
                            children: vec![],
                        }],
                    },
                    TreeNode {
                        id: 11,
                        value: 200,
                        children: vec![],
                    },
                ],
            },
            TreeNode {
                id: 1,
                value: 400,
                children: vec![],
            },
        ]
    }

    #[test]
    fn sunburst_angles_and_hit_testing() {
        let sectors = sunburst_layout(&sample_tree(), 1000, 40.0, 30.0, 4, 0.01);
        assert_eq!(sectors.len(), 5);
        let root0 = sectors.iter().find(|s| s.id == 0).unwrap();
        assert_eq!(root0.depth, 0);
        assert!(((root0.end_angle - root0.start_angle) - TAU * 0.6).abs() < 0.01);
        let mid_angle = (root0.start_angle + root0.end_angle) * 0.5;
        let mid_r = (root0.inner_r + root0.outer_r) * 0.5;
        let (sin, cos) = mid_angle.sin_cos();
        assert!(hit_test_arc(
            100.0 + mid_r * cos,
            100.0 + mid_r * sin,
            100.0,
            100.0,
            root0
        ));
        assert!(!hit_test_arc(100.0, 100.0, 100.0, 100.0, root0));
        assert!(arc_polygon_points(100.0, 100.0, root0, 0.2).len() >= 6);
    }

    #[test]
    fn icicle_bars_tile_proportionally() {
        let area = Cell {
            x: 10.0,
            y: 20.0,
            w: 500.0,
            h: 200.0,
        };
        let bars = icicle_layout(&sample_tree(), 1000, area, 30.0, 4, 1.0);
        let d0: f32 = bars.iter().filter(|b| b.depth == 0).map(|b| b.cell.w).sum();
        assert!((d0 - 500.0).abs() < 0.5);
        let child = bars.iter().find(|b| b.id == 10).unwrap();
        assert!((child.cell.w - 200.0).abs() < 0.5);
        assert_eq!(child.depth, 1);
    }

    #[test]
    fn bubbles_are_non_overlapping_and_proportional() {
        let area = Cell {
            x: 0.0,
            y: 0.0,
            w: 600.0,
            h: 400.0,
        };
        let values = [900.0, 400.0, 100.0, 0.0, -5.0, 250.0, 50.0];
        let bubbles = pack_bubbles(&values, area, 8.0);
        assert_eq!(bubbles.len(), values.len());
        assert_eq!(bubbles[3].r, 0.0);
        assert_eq!(bubbles[4].r, 0.0);
        let ratio = bubbles[0].r / bubbles[2].r;
        assert!(
            (ratio - 3.0).abs() < 0.05,
            "radius ratio should be sqrt(900/100)=3, got {ratio}"
        );
        for b in bubbles.iter().filter(|b| b.r > 0.0) {
            assert!(b.x - b.r >= area.x && b.x + b.r <= area.x + area.w);
            assert!(b.y - b.r >= area.y && b.y + b.r <= area.y + area.h);
        }
        for i in 0..bubbles.len() {
            for j in (i + 1)..bubbles.len() {
                if bubbles[i].r == 0.0 || bubbles[j].r == 0.0 {
                    continue;
                }
                let dx = bubbles[i].x - bubbles[j].x;
                let dy = bubbles[i].y - bubbles[j].y;
                let dist = (dx * dx + dy * dy).sqrt();
                assert!(dist + 0.5 >= bubbles[i].r + bubbles[j].r, "bubbles {i} & {j} overlap");
            }
        }
    }
}
