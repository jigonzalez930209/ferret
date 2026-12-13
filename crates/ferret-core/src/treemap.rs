//! Squarified treemap layout (Bruls, Huizing and van Wijk): splits a rectangle into
//! one rectangle per value, each with an area proportional to its value, keeping them
//! as close to squares as possible so they are easy to see, compare and click.

/// A rectangle: left, top, width, height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Cell {
    pub fn area(&self) -> f32 {
        self.w * self.h
    }
}

/// One cell per value, in the order of `values`. Zero and negative values get an empty
/// cell. The cells tile `area` exactly when any value is positive.
pub fn squarify(values: &[f64], area: Cell) -> Vec<Cell> {
    let mut out = vec![
        Cell {
            x: area.x,
            y: area.y,
            w: 0.0,
            h: 0.0
        };
        values.len()
    ];
    let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
    if total <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return out;
    }
    // Largest first: that is what makes the rows square.
    let mut order: Vec<usize> = (0..values.len()).filter(|&i| values[i] > 0.0).collect();
    order.sort_by(|&a, &b| values[b].total_cmp(&values[a]));
    let scale = f64::from(area.w) * f64::from(area.h) / total;
    let scaled: Vec<f64> = order.iter().map(|&i| values[i] * scale).collect();

    let (mut x, mut y, mut w, mut h) = (
        f64::from(area.x),
        f64::from(area.y),
        f64::from(area.w),
        f64::from(area.h),
    );
    let mut start = 0;
    while start < scaled.len() {
        let side = w.min(h);
        // Grow the row while that does not make its worst aspect ratio worse.
        let mut end = start + 1;
        while end < scaled.len() && worst(&scaled[start..=end], side) <= worst(&scaled[start..end], side) {
            end += 1;
        }
        let row = &scaled[start..end];
        let sum: f64 = row.iter().sum();
        let last = end == scaled.len();
        if w >= h {
            // A column at the left, as wide as the row's area needs.
            let col_w = if last { w } else { sum / h };
            let mut cy = y;
            for (k, v) in row.iter().enumerate() {
                let ch = if k + 1 == row.len() { y + h - cy } else { v / col_w };
                out[order[start + k]] = cell(x, cy, col_w, ch);
                cy += ch;
            }
            x += col_w;
            w -= col_w;
        } else {
            let row_h = if last { h } else { sum / w };
            let mut cx = x;
            for (k, v) in row.iter().enumerate() {
                let cw = if k + 1 == row.len() { x + w - cx } else { v / row_h };
                out[order[start + k]] = cell(cx, y, cw, row_h);
                cx += cw;
            }
            y += row_h;
            h -= row_h;
        }
        start = end;
    }
    out
}

fn cell(x: f64, y: f64, w: f64, h: f64) -> Cell {
    Cell {
        x: x as f32,
        y: y as f32,
        w: w.max(0.0) as f32,
        h: h.max(0.0) as f32,
    }
}

/// The worst aspect ratio in a row laid along `side`.
fn worst(row: &[f64], side: f64) -> f64 {
    let sum: f64 = row.iter().sum();
    let (min, max) = row
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max / sum2).max(sum2 / (s2 * min))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Cell = Cell {
        x: 10.0,
        y: 20.0,
        w: 600.0,
        h: 400.0,
    };

    fn inside(c: &Cell, a: &Cell) -> bool {
        let e = 0.01;
        c.x >= a.x - e && c.y >= a.y - e && c.x + c.w <= a.x + a.w + e && c.y + c.h <= a.y + a.h + e
    }

    fn overlap(a: &Cell, b: &Cell) -> f32 {
        let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
        let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        w.max(0.0) * h.max(0.0)
    }

    #[test]
    fn areas_are_proportional_and_tile_the_rectangle() {
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let cells = squarify(&values, AREA);
        let total: f64 = values.iter().sum();
        for (v, c) in values.iter().zip(&cells) {
            let expected = (v / total) as f32 * AREA.area();
            assert!((c.area() - expected).abs() < 1.0, "{v}: {} vs {expected}", c.area());
            assert!(inside(c, &AREA));
        }
        let sum: f32 = cells.iter().map(Cell::area).sum();
        assert!((sum - AREA.area()).abs() < 1.0);
        for i in 0..cells.len() {
            for j in i + 1..cells.len() {
                assert!(overlap(&cells[i], &cells[j]) < 0.5, "{i} and {j} overlap");
            }
        }
    }

    #[test]
    fn cells_stay_close_to_squares() {
        let values: Vec<f64> = (1..=30).map(f64::from).collect();
        let cells = squarify(&values, AREA);
        let worst = cells.iter().map(|c| (c.w / c.h).max(c.h / c.w)).fold(0.0f32, f32::max);
        assert!(worst < 4.0, "worst aspect ratio {worst}");
    }

    #[test]
    fn keeps_input_order_and_handles_empty_values() {
        let cells = squarify(&[0.0, 5.0, -1.0, 5.0], AREA);
        assert_eq!(cells[0].area(), 0.0);
        assert_eq!(cells[2].area(), 0.0);
        assert!((cells[1].area() - cells[3].area()).abs() < 1.0);
        assert!(squarify(&[], AREA).is_empty());
        assert!(squarify(&[0.0, 0.0], AREA).iter().all(|c| c.area() == 0.0));
        let one = squarify(&[42.0], AREA);
        assert_eq!(one[0], AREA);
        let flat = Cell { w: 0.0, ..AREA };
        assert_eq!(squarify(&[1.0], flat)[0].area(), 0.0);
    }

    #[test]
    fn one_huge_value_among_tiny_ones() {
        let mut values = vec![1e12];
        values.extend(std::iter::repeat_n(1.0, 50));
        let cells = squarify(&values, AREA);
        assert!(cells[0].area() > AREA.area() * 0.99);
        assert!(
            cells
                .iter()
                .all(|c| inside(c, &AREA) && c.w.is_finite() && c.h.is_finite())
        );
    }
}
