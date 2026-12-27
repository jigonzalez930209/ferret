//! A solid that a plugin gives as triangles, drawn without a graphics card from wherever it
//! is looked at, over the floor it stands on.
//!
//! The file (little-endian): `FERRET3D`, the number of triangles and of textures as `u32`;
//! each texture as width, height and its RGBA pixels; and each triangle as three positions
//! (`f32`, Z up), three normals (`i8`), three RGB colors, three places in the texture (`f32`,
//! from the top left) and the number of its texture (`u32::MAX` for none).
//!
//! `scene-v2` goes on after the triangles: `PARTS-V2`; the unit of the positions (its length as
//! `u8` and the text, which may be empty); how many parts as `u32`; and each part as the number
//! of the one it is in (`u32::MAX` for none, always one before it), how many triangles it has of
//! those that follow, and its name (its length as `u16` and the text).
use std::ops::Range;
use std::path::Path;

type V3 = [f32; 3];

pub const MAGIC: &[u8; 8] = b"FERRET3D";
pub const MAX_TRIANGLES: usize = 1_500_000;
const MAX_TEXTURES: usize = 64;
const MAX_TEXTURE_SIDE: usize = 4096;
/// What goes before the parts.
pub const PARTS: &[u8; 8] = b"PARTS-V2";
pub const MAX_PARTS: usize = 20_000;
const MAX_NAME: usize = 1024;
/// A part inside another, inside another.
const MAX_DEPTH: usize = 64;
/// The bytes of a triangle in the file.
const TRIANGLE: usize = 36 + 9 + 9 + 24 + 4;
/// The largest file with all that.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
/// The floor goes this many times as far as the solid.
const FLOOR: f32 = 1.7;

struct Triangle {
    points: [V3; 3],
    normals: [[i8; 3]; 3],
    colors: [[u8; 3]; 3],
    uvs: [[f32; 2]; 3],
    texture: u32,
}

struct Texture {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// A piece of the solid with a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// The one it is in.
    pub parent: Option<usize>,
    /// How many it is inside of.
    pub depth: usize,
    /// Its own triangles, without those of the parts in it.
    triangles: Range<usize>,
    low: V3,
    high: V3,
    /// Negative when its faces look inwards.
    volume: f64,
    /// It has no holes, so it has an inside.
    closed: bool,
}

/// What of the solid is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The parts that are not.
    pub hidden: Vec<bool>,
    pub cut: Option<Cut>,
    /// The edges of the triangles.
    pub wires: bool,
}

/// A plane that takes away what is beyond it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// 0, 1 and 2 for X, Y and Z.
    pub axis: usize,
    /// From one side of the solid (0) to the other (1).
    pub at: f32,
    /// It takes the other side away.
    pub flip: bool,
}

/// How large is what is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Along X, Y and Z.
    pub size: V3,
    /// None when something has holes: it has no inside.
    pub volume: Option<f64>,
    pub triangles: usize,
}

pub struct Scene {
    triangles: Vec<Triangle>,
    /// One without a name when the file has none.
    parts: Vec<Part>,
    /// What a unit is, as `mm`.
    pub unit: String,
    textures: Vec<Texture>,
    centre: V3,
    /// From the centre to the farthest point.
    radius: f32,
    /// The corners, from the centre.
    low: V3,
    high: V3,
}

/// From where it is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Around the vertical, in radians.
    pub yaw: f32,
    /// How far from above; negative from below.
    pub pitch: f32,
    pub zoom: f32,
    /// Moved aside, in parts of the height of the picture.
    pub pan: [f32; 2],
}

impl Default for Camera {
    /// From a corner, a little from above.
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.42,
            zoom: 1.0,
            pan: [0.0; 2],
        }
    }
}

impl Camera {
    /// Turned as a hand that takes the front of the solid; the numbers are parts of the
    /// height of the picture.
    pub fn drag(&mut self, x: f32, y: f32) {
        use std::f32::consts::{FRAC_PI_2, PI, TAU};
        self.yaw = (self.yaw + x * PI).rem_euclid(TAU);
        self.pitch = (self.pitch + y * PI).clamp(-FRAC_PI_2, FRAC_PI_2);
    }
}

/// How a picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub width: usize,
    pub height: usize,
    /// Each pixel is the mean of these by these.
    pub smooth: usize,
    /// The color of the floor; without it there is none.
    pub floor: Option<[u8; 3]>,
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { a.map(|c| c / l) } else { a }
}

/// Reads one number after another.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }
    fn floats<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Some(out)
    }
    fn text(&mut self, len: usize) -> Option<String> {
        let (text, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        // It is shown in one line.
        let text = std::str::from_utf8(text).ok()?;
        Some(text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect())
    }
}

/// The parts of a file, whose triangles go one part after another.
fn parts(b: &mut Bytes<'_>, triangles: usize) -> Option<(String, Vec<Part>)> {
    if &b.take::<8>()? != PARTS {
        return None;
    }
    let len = usize::from(b.take::<1>()?[0]);
    let unit = b.text(len)?;
    let count = b.u32()? as usize;
    if count == 0 || count > MAX_PARTS {
        return None;
    }
    let mut out: Vec<Part> = Vec::with_capacity(count);
    let mut first = 0usize;
    for _ in 0..count {
        let parent = Some(b.u32()?).filter(|p| *p != u32::MAX).map(|p| p as usize);
        let depth = match parent {
            Some(p) => out.get(p)?.depth + 1,
            None => 0,
        };
        let end = first.checked_add(b.u32()? as usize).filter(|e| *e <= triangles)?;
        let len = usize::from(u16::from_le_bytes(b.take()?));
        if depth > MAX_DEPTH || len > MAX_NAME {
            return None;
        }
        out.push(Part::new(b.text(len)?, parent, depth, first..end));
        first = end;
    }
    (first == triangles && b.0.is_empty()).then_some((unit, out))
}

impl Part {
    fn new(name: String, parent: Option<usize>, depth: usize, triangles: Range<usize>) -> Self {
        Self {
            name,
            parent,
            depth,
            triangles,
            low: [f32::MAX; 3],
            high: [f32::MIN; 3],
            volume: 0.0,
            closed: false,
        }
    }

    /// Measures it.
    fn measure(&mut self, all: &[Triangle]) {
        let own = all.get(self.triangles.clone()).unwrap_or_default();
        // In a surface without holes each edge is walked once in each direction, so that all
        // of them add up to nothing.
        let mut edges = 0u64;
        for t in own {
            for p in &t.points {
                self.low = std::array::from_fn(|c| self.low[c].min(p[c]));
                self.high = std::array::from_fn(|c| self.high[c].max(p[c]));
            }
            let keys = t.points.map(corner);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (keys[a], keys[b]);
                if a < b {
                    edges = edges.wrapping_add(mix(a ^ mix(b)));
                } else if b < a {
                    edges = edges.wrapping_sub(mix(b ^ mix(a)));
                }
            }
            let [a, b, c] = t.points.map(|p| p.map(f64::from));
            self.volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0;
        }
        self.closed = !own.is_empty() && edges == 0 && self.volume != 0.0;
    }
}

/// Spreads the bits of a number.
fn mix(n: u64) -> u64 {
    let n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 31)
}

/// The same number for the same point.
fn corner(p: V3) -> u64 {
    // Zero and minus zero are the same place.
    p.iter()
        .fold(0x9e37_79b9_7f4a_7c15, |h, c| mix(h ^ u64::from((c + 0.0).to_bits())))
}

impl Scene {
    pub fn open(path: &Path) -> Option<Self> {
        if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
            return None;
        }
        Self::read(&std::fs::read(path).ok()?)
    }

    /// None when anything in it is not as it should.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut b = Bytes(bytes);
        if &b.take::<8>()? != MAGIC {
            return None;
        }
        let (count, images) = (b.u32()? as usize, b.u32()? as usize);
        if count == 0 || count > MAX_TRIANGLES || images > MAX_TEXTURES {
            return None;
        }
        let mut textures = Vec::with_capacity(images);
        for _ in 0..images {
            let (width, height) = (b.u32()? as usize, b.u32()? as usize);
            if width == 0 || height == 0 || width.max(height) > MAX_TEXTURE_SIDE {
                return None;
            }
            let (rgba, rest) = b.0.split_at_checked(width * height * 4)?;
            b.0 = rest;
            textures.push(Texture {
                width,
                height,
                rgba: rgba.to_vec(),
            });
        }
        if b.0.len() < count * TRIANGLE {
            return None;
        }
        let mut triangles = Vec::with_capacity(count);
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for _ in 0..count {
            let points = [b.floats()?, b.floats()?, b.floats()?];
            for p in &points {
                for c in 0..3 {
                    if !p[c].is_finite() {
                        return None;
                    }
                    low[c] = low[c].min(p[c]);
                    high[c] = high[c].max(p[c]);
                }
            }
            let mut three = || Some([b.take::<3>()?, b.take::<3>()?, b.take::<3>()?]);
            let normals = three()?.map(|n| n.map(|c| c as i8));
            let colors = three()?;
            triangles.push(Triangle {
                points,
                normals,
                colors,
                uvs: [b.floats()?, b.floats()?, b.floats()?],
                texture: b.u32()?,
            });
        }
        let (unit, mut parts) = if b.0.is_empty() {
            (String::new(), vec![Part::new(String::new(), None, 0, 0..count)])
        } else {
            parts(&mut b, count)?
        };
        let centre: V3 = std::array::from_fn(|c| low[c] / 2.0 + high[c] / 2.0);
        let mut radius = 0f32;
        for p in triangles.iter_mut().flat_map(|t| &mut t.points) {
            *p = std::array::from_fn(|c| p[c] - centre[c]);
            radius = radius.max(dot(*p, *p).sqrt());
        }
        for part in &mut parts {
            part.measure(&triangles);
        }
        (radius.is_finite() && radius > 0.0).then_some(Self {
            triangles,
            parts,
            unit,
            textures,
            centre,
            radius,
            low: std::array::from_fn(|c| low[c] - centre[c]),
            high: std::array::from_fn(|c| high[c] - centre[c]),
        })
    }

    /// Its parts with a name, each one after the one it is in.
    pub fn parts(&self) -> &[Part] {
        match self.parts.as_slice() {
            [one] if one.name.is_empty() => &[],
            all => all,
        }
    }

    /// Whether each part is shown.
    pub fn shown(&self, view: &View) -> Vec<bool> {
        (0..self.parts.len())
            .map(|i| !view.hidden.get(i).copied().unwrap_or(false))
            .collect()
    }

    /// A part and all those in it, at any depth.
    pub fn within(&self, part: usize) -> Vec<bool> {
        let mut out = vec![false; self.parts.len()];
        for i in 0..out.len() {
            out[i] = i == part || self.parts[i].parent.is_some_and(|p| out[p]);
        }
        out
    }

    /// How large is what is shown, without the cut. None when nothing is.
    pub fn measure(&self, view: &View) -> Option<Measure> {
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        let (mut volume, mut triangles) = (Some(0.0), 0);
        let shown = self.shown(view);
        for (part, _) in self
            .parts
            .iter()
            .zip(shown)
            .filter(|(p, on)| *on && !p.triangles.is_empty())
        {
            low = std::array::from_fn(|c| low[c].min(part.low[c]));
            high = std::array::from_fn(|c| high[c].max(part.high[c]));
            volume = volume.filter(|_| part.closed).map(|v| v + part.volume.abs());
            triangles += part.triangles.len();
        }
        (triangles > 0).then_some(Measure {
            size: std::array::from_fn(|c| high[c] - low[c]),
            volume,
            triangles,
        })
    }

    /// Where a cut is, in the numbers of the file.
    pub fn cut_at(&self, cut: &Cut) -> f32 {
        self.plane(cut) + self.centre[cut.axis.min(2)]
    }

    /// Where a cut is, from the centre.
    fn plane(&self, cut: &Cut) -> f32 {
        let axis = cut.axis.min(2);
        self.low[axis] + (self.high[axis] - self.low[axis]) * cut.at.clamp(0.0, 1.0)
    }

    pub fn triangles(&self) -> usize {
        self.triangles.len()
    }

    /// The picture as RGBA, clear where there is nothing.
    pub fn draw(&self, camera: &Camera, look: &Look, view: &View) -> Vec<u8> {
        let smooth = look.smooth.max(1);
        let (width, height) = (look.width * smooth, look.height * smooth);
        let mut out = vec![0u8; look.width * look.height * 4];
        if out.is_empty() {
            return out;
        }
        let eye = Eye::new(self, camera, width, height);
        let (shown, cut) = (self.shown(view), view.cut.map(|c| (c, self.plane(&c))));
        let drawing = Drawing {
            eye: &eye,
            shown: &shown,
            cut,
            wires: view.wires,
            smooth,
        };
        let threads = std::thread::available_parallelism().map_or(2, usize::from).clamp(1, 8);
        // Where each triangle falls, and then the picture in strips: each thread has its own.
        let mut placed = vec![[[0f32; 3]; 3]; self.triangles.len()];
        let part = self.triangles.len().div_ceil(threads);
        std::thread::scope(|scope| {
            for (to, from) in placed.chunks_mut(part).zip(self.triangles.chunks(part)) {
                let eye = &eye;
                scope.spawn(move || {
                    for (p, t) in to.iter_mut().zip(from) {
                        *p = t.points.map(|q| eye.place(q));
                    }
                });
            }
        });
        // More strips than threads would be fairer, but each one walks all the triangles.
        let rows = look.height.div_ceil(threads);
        std::thread::scope(|scope| {
            for (i, strip) in out.chunks_mut(rows * look.width * 4).enumerate() {
                let (drawing, placed) = (&drawing, &placed);
                scope.spawn(move || self.strip(drawing, placed, i * rows * smooth, look, strip));
            }
        });
        out
    }

    /// Some rows of the picture, from the one `top` down.
    fn strip(&self, drawing: &Drawing<'_>, placed: &[[V3; 3]], top: usize, look: &Look, out: &mut [u8]) {
        let (eye, smooth) = (drawing.eye, drawing.smooth);
        let width = look.width * smooth;
        let height = out.len() / 4 / look.width * smooth;
        let mut near = vec![f32::MIN; width * height];
        let mut color = vec![[0f32; 3]; width * height];
        let mut inside = vec![Inside::default(); if drawing.cut.is_some() { width * height } else { 0 }];
        let (y0, y1) = (top as f32, (top + height) as f32);
        for (number, part) in self.parts.iter().enumerate().filter(|(i, _)| drawing.shown[*i]) {
            for i in part.triangles.clone() {
                let (t, [a, b, c]) = (&self.triangles[i], &placed[i]);
                let (high, low) = (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]));
                if low < y0 || high > y1 {
                    continue;
                }
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                if area == 0.0 || !area.is_finite() {
                    continue;
                }
                let left = a[0].min(b[0]).min(c[0]).max(0.0) as usize;
                let right = ((a[0].max(b[0]).max(c[0]).max(-1.0) + 1.0) as usize).min(width);
                let first = (high.max(y0) - y0) as usize;
                let last = ((low - y0 + 1.0) as usize).min(height);
                let edges = [Edge::new(b, c, area), Edge::new(c, a, area), Edge::new(a, b, area)];
                // On screen down is more, so a face that looks here goes the other way round.
                let back = (area > 0.0) == (part.volume > 0.0);
                let mut normals: Option<[V3; 3]> = None;
                for y in first..last {
                    let py = y as f32 + y0 + 0.5;
                    for x in left..right {
                        let px = x as f32 + 0.5;
                        let to = [edges[0].from(px, py), edges[1].from(px, py), edges[2].from(px, py)];
                        if !(0..3).all(|k| to[k] > 0.0 || (to[k] == 0.0 && edges[k].owned)) {
                            continue;
                        }
                        let [u, v, w] = to.map(|e| e / area.abs());
                        let at = y * width + x;
                        if let Some((cut, plane)) = &drawing.cut {
                            let along = |k: usize| t.points[k][cut.axis.min(2)];
                            let here = along(0) * u + along(1) * v + along(2) * w;
                            if if cut.flip { here < *plane } else { here > *plane } {
                                continue;
                            }
                            if part.closed {
                                inside[at].pass(number as u32 + 1, back, t.colors[0]);
                            }
                        }
                        let z = a[2] * u + b[2] * v + c[2] * w;
                        if z <= near[at] {
                            continue;
                        }
                        let Some(paint) = self.color(t, [u, v, w]) else {
                            continue;
                        };
                        let [p, q, r] = *normals
                            .get_or_insert_with(|| t.normals.map(|n| eye.turn(n.map(|c| f32::from(c) / 127.0))));
                        let n = unit(std::array::from_fn(|k| p[k] * u + q[k] * v + r[k] * w));
                        near[at] = z;
                        color[at] = light(paint, n);
                        if drawing.wires {
                            color[at] = wire(color[at], &edges, to, area.abs(), smooth as f32);
                        }
                    }
                }
            }
        }
        if let Some((cut, plane)) = &drawing.cut {
            for (i, pixel) in inside.iter_mut().enumerate() {
                let Some(paint) = pixel.color() else { continue };
                let (x, y) = (i % width, i / width + top);
                near[i] = eye.depth(cut.axis.min(2), *plane, x as f32 + 0.5, y as f32 + 0.5);
                // Drawn with slanted lines, as the sections of a plan.
                let line = (x + y) / smooth % 9 < 2;
                color[i] = paint.map(|c| {
                    let c = f32::from(c) / 255.0 * 0.75 + 0.2;
                    if line { c * 0.6 } else { c }
                });
            }
        }
        let floor = look.floor.map(|c| c.map(|v| f32::from(v) / 255.0));
        let share = 1.0 / (smooth * smooth) as f32;
        for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % look.width * smooth, i / look.width * smooth);
            let (mut sum, mut cover) = ([0f32; 3], 0f32);
            for (j, k) in (0..smooth * smooth).map(|n| (n / smooth, n % smooth)) {
                let at = (y + j) * width + x + k;
                let solid = near[at] > f32::MIN;
                let (mut c, mut a) = (color[at], if solid { 1.0 } else { 0.0 });
                if let Some(tone) = floor {
                    let (alpha, depth) = eye.floor(self, (x + k) as f32 + 0.5, (y + j + top) as f32 + 0.5);
                    if !solid {
                        (c, a) = (tone.map(|t| t * alpha), alpha);
                    } else if depth > near[at] {
                        c = std::array::from_fn(|n| tone[n] * alpha + c[n] * (1.0 - alpha));
                    }
                }
                sum = std::array::from_fn(|n| sum[n] + c[n]);
                cover += a;
            }
            if cover > 0.0 {
                let [r, g, b] = sum.map(|c| (c / cover * 255.0 + 0.5) as u8);
                *pixel = [r, g, b, (cover * share * 255.0 + 0.5) as u8];
            }
        }
    }

    /// The color at a point of a face; none where its texture is see-through.
    fn color(&self, t: &Triangle, at: V3) -> Option<V3> {
        let [a, b, c] = t.colors;
        let mix = |k: usize| f32::from(a[k]) * at[0] + f32::from(b[k]) * at[1] + f32::from(c[k]) * at[2];
        let color: V3 = std::array::from_fn(|k| mix(k) / 255.0);
        let Some(image) = self.textures.get(t.texture as usize) else {
            return Some(color);
        };
        let place = |k: usize, side: usize| {
            let c = t.uvs[0][k] * at[0] + t.uvs[1][k] * at[1] + t.uvs[2][k] * at[2];
            // It repeats.
            ((c.rem_euclid(1.0) * side as f32) as usize).min(side - 1)
        };
        let i = (place(1, image.height) * image.width + place(0, image.width)) * 4;
        if image.rgba[i + 3] < 90 {
            return None;
        }
        Some(std::array::from_fn(|k| color[k] * f32::from(image.rgba[i + k]) / 255.0))
    }
}

/// What is the same for all the picture.
struct Drawing<'a> {
    eye: &'a Eye,
    /// By part.
    shown: &'a [bool],
    /// With its place from the centre.
    cut: Option<(Cut, f32)>,
    wires: bool,
    smooth: usize,
}

/// A side of a triangle on screen. Two triangles that share it get the same number with the
/// opposite sign, so that each pixel is of one of them and only one.
struct Edge {
    from: [f32; 2],
    by: [f32; 2],
    /// It has the pixels that fall right on it.
    owned: bool,
}

impl Edge {
    fn new(a: &V3, b: &V3, area: f32) -> Self {
        let swap = (a[0], a[1]) > (b[0], b[1]);
        let (p, q) = if swap { (b, a) } else { (a, b) };
        let sign = if swap == (area > 0.0) { -1.0 } else { 1.0 };
        let by = [(q[0] - p[0]) * sign, (q[1] - p[1]) * sign];
        Self {
            from: [p[0], p[1]],
            by,
            owned: by[1] < 0.0 || (by[1] == 0.0 && by[0] > 0.0),
        }
    }

    /// How far in a point is, times the length of the side.
    fn from(&self, x: f32, y: f32) -> f32 {
        self.by[0] * (y - self.from[1]) - self.by[1] * (x - self.from[0])
    }
}

/// Whether the plane of a cut is inside something at a pixel: what is behind it has more
/// faces seen from inside than from outside. The triangles come part by part.
#[derive(Clone, Copy, Default)]
struct Inside {
    /// From 1.
    part: u32,
    faces: i32,
    color: [u8; 3],
    found: Option<[u8; 3]>,
}

impl Inside {
    fn pass(&mut self, part: u32, back: bool, color: [u8; 3]) {
        if self.part != part {
            self.found = self.color();
            (self.part, self.faces) = (part, 0);
        }
        self.faces += if back { 1 } else { -1 };
        self.color = color;
    }

    /// The color of what is cut there.
    fn color(&self) -> Option<[u8; 3]> {
        // A part inside another is the one that is seen.
        if self.faces > 0 { Some(self.color) } else { self.found }
    }
}

/// The color of a pixel with the sides of its triangle over it.
fn wire(color: V3, edges: &[Edge; 3], to: V3, area: f32, smooth: f32) -> V3 {
    let long = edges.iter().map(|e| e.by[0].hypot(e.by[1]));
    let longest = long.clone().fold(0f32, f32::max);
    let away = long.zip(to).fold(f32::MAX, |best, (l, e)| best.min(e / l.max(1e-6)));
    // Where the triangles are tiny it would be all lines.
    let room = (area / longest.max(1e-6) / (6.0 * smooth)).min(1.0);
    let line = (1.0 + 0.5 * smooth - away).clamp(0.0, 1.0) * 0.75 * room;
    // Dark over what is light, and light over what is dark.
    let over = if color[0] * 0.3 + color[1] * 0.6 + color[2] * 0.1 > 0.35 {
        0.05
    } else {
        0.95
    };
    color.map(|c| c * (1.0 - line) + over * line)
}

/// From the solid to the picture: right, down and towards who looks.
struct Eye {
    yaw: (f32, f32),
    pitch: (f32, f32),
    /// Pixels in a unit.
    scale: f32,
    centre: [f32; 2],
    /// Between two lines of the floor, in units.
    step: f32,
}

impl Eye {
    fn new(scene: &Scene, camera: &Camera, width: usize, height: usize) -> Self {
        let (w, h) = (width as f32, height as f32);
        // Around ten lines from side to side, at 1, 2 or 5 of something.
        let rough = scene.radius / 5.0;
        let ten = 10f32.powf(rough.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
        Self {
            yaw: camera.yaw.sin_cos(),
            pitch: camera.pitch.sin_cos(),
            // Whole whichever way it is turned.
            scale: w.min(h) / 2.0 / scene.radius * 0.94 * camera.zoom,
            centre: [w / 2.0 + camera.pan[0] * h, h / 2.0 + camera.pan[1] * h],
            step: step.into_iter().find(|s| *s >= rough).unwrap_or(rough),
        }
    }

    fn turn(&self, p: V3) -> V3 {
        let ((sin, cos), (up, along)) = (self.yaw, self.pitch);
        let (x, y) = (p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos);
        [x, -(p[2] * along + y * up), p[2] * up - y * along]
    }

    fn place(&self, p: V3) -> V3 {
        let [x, y, z] = self.turn(p).map(|c| c * self.scale);
        [x + self.centre[0], y + self.centre[1], z]
    }

    /// How near a plane across an axis is at a pixel.
    fn depth(&self, axis: usize, plane: f32, px: f32, py: f32) -> f32 {
        let ((sin, cos), (up, along)) = (self.yaw, self.pitch);
        let (x, down) = ((px - self.centre[0]) / self.scale, (py - self.centre[1]) / self.scale);
        // Where the pixel is with no depth, and what a unit towards who looks moves it.
        let (y0, y1) = (-down * up, -along);
        let (here, by) = match axis {
            0 => (x * cos + y0 * sin, y1 * sin),
            1 => (y0 * cos - x * sin, y1 * cos),
            _ => (-down * along, up),
        };
        if by.abs() < 1e-6 {
            f32::MIN / 2.0
        } else {
            (plane - here) / by * self.scale
        }
    }

    /// How much of the floor is seen at a pixel, and how near it is.
    fn floor(&self, scene: &Scene, px: f32, py: f32) -> (f32, f32) {
        let ((sin, cos), (up, along)) = (self.yaw, self.pitch);
        // From its edge it is only a line.
        if up.abs() < 0.03 {
            return (0.0, f32::MIN);
        }
        let (x, down) = ((px - self.centre[0]) / self.scale, (py - self.centre[1]) / self.scale);
        // A little under the solid, not to be mixed with its base.
        let z = scene.low[2] - scene.radius * 0.004;
        let y = (-down - z * along) / up;
        let far = x.hypot(y) / (scene.radius * FLOOR);
        if far >= 1.0 {
            return (0.0, f32::MIN);
        }
        // The lines are where the numbers of the file are round.
        let at = [x * cos + y * sin + scene.centre[0], y * cos - x * sin + scene.centre[1]];
        // What a pixel covers of each side.
        let (wide, deep) = (1.0 / self.scale, 1.0 / (self.scale * up.abs()));
        let covers = [cos.abs() * wide + sin.abs() * deep, sin.abs() * wide + cos.abs() * deep];
        let line = (0..2).fold(0f32, |best, k| {
            let away = (at[k] / self.step - (at[k] / self.step).round()).abs() * self.step;
            best.max((1.3 - away / covers[k]).clamp(0.0, 1.0))
        });
        let fade = ((1.0 - far) * 2.5).min(1.0);
        ((0.10 + 0.40 * line) * fade, (z * up - y * along) * self.scale)
    }
}

/// A lamp over the left shoulder, the light of the sky and a little shine.
fn light(color: V3, n: V3) -> V3 {
    // A surface seen from behind is lit as from the front.
    let n = if n[2] < 0.0 { n.map(|c| -c) } else { n };
    let lamp = unit([-0.45, -0.65, 0.75]);
    let sky = 0.36 + 0.10 * -n[1];
    let lit = sky + 0.62 * dot(n, lamp).max(0.0);
    let half = unit([lamp[0], lamp[1], lamp[2] + 1.0]);
    let shine = 0.16 * dot(n, half).max(0.0).powi(40);
    color.map(|c| (c * lit + shine).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box of 2 × 2 × 2 that stands on 10, blue but for its red top.
    fn cube() -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(12u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        for axis in 0..3 {
            for side in [-1i8, 1] {
                let corner = |i: usize| {
                    let (u, v) = ([-1.0, 1.0, 1.0, -1.0][i], [-1.0, -1.0, 1.0, 1.0][i]);
                    let mut p = [0f32; 3];
                    (p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3]) = (f32::from(side), u, v);
                    [p[0], p[1], p[2] + 11.0]
                };
                let mut n = [0i8; 3];
                n[axis] = side * 127;
                let color = if axis == 2 && side == 1 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                };
                for t in [[0, 1, 2], [0, 2, 3]] {
                    out.extend(t.iter().flat_map(|i| corner(*i)).flat_map(f32::to_le_bytes));
                    out.extend([n; 3].as_flattened().iter().map(|c| *c as u8));
                    out.extend([color; 3].as_flattened());
                    out.extend([0u8; 24]);
                    out.extend(u32::MAX.to_le_bytes());
                }
            }
        }
        out
    }

    const LOOK: Look = Look {
        width: 120,
        height: 100,
        smooth: 2,
        floor: None,
    };

    fn at(img: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * LOOK.width + x) * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn a_box_from_each_side() {
        let scene = Scene::read(&cube()).unwrap();
        assert_eq!((scene.triangles(), scene.low[2]), (12, -1.0));
        let seen = |pitch| {
            let camera = Camera {
                pitch,
                ..Camera::default()
            };
            at(&scene.draw(&camera, &LOOK, &View::default()), 60, 50)
        };
        let (above, below) = (seen(1.5), seen(-1.5));
        assert!(above[0] > 100 && above[2] < 80 && above[3] == 255, "{above:?}");
        assert!(below[2] > 100 && below[0] < 80 && below[3] == 255, "{below:?}");
        // It is never cut, whichever way it is turned.
        for i in 0..30 {
            let mut camera = Camera::default();
            camera.drag(i as f32 * 0.13, i as f32 * 0.09 - 1.0);
            let img = scene.draw(&camera, &LOOK, &View::default());
            assert!((0..120).all(|x| at(&img, x, 0)[3] == 0 && at(&img, x, 99)[3] == 0));
        }
    }

    #[test]
    fn the_hand_takes_the_front() {
        let camera = Camera::default();
        let mut turned = camera;
        turned.drag(0.05, 0.05);
        let scene = Scene::read(&cube()).unwrap();
        let front = |c: &Camera| {
            // The nearest point goes with the pointer.
            let eye = Eye::new(&scene, c, 120, 100);
            let (yaw, pitch) = (camera.yaw, camera.pitch);
            eye.place([-yaw.sin() * pitch.cos(), -yaw.cos() * pitch.cos(), pitch.sin()])
        };
        let (before, after) = (front(&camera), front(&turned));
        assert!(
            after[0] > before[0] + 1.0 && after[1] > before[1] + 1.0,
            "{before:?} {after:?}"
        );
        turned.drag(0.0, 9.0);
        assert_eq!(turned.pitch, std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn the_floor_is_under_it() {
        let scene = Scene::read(&cube()).unwrap();
        let look = Look {
            floor: Some([0, 255, 0]),
            ..LOOK
        };
        let from = |pitch| {
            let camera = Camera {
                pitch,
                ..Camera::default()
            };
            (
                scene.draw(&camera, &LOOK, &View::default()),
                scene.draw(&camera, &look, &View::default()),
            )
        };
        // From above the box hides it, and it is seen around.
        let (bare, floor) = from(0.6);
        assert_eq!(at(&bare, 60, 50), at(&floor, 60, 50));
        let around = |img: &[u8]| {
            img.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 0 && p[3] < 200 && p[1] > 200)
                .count()
        };
        assert_eq!(around(&bare), 0);
        assert!(around(&floor) > 1500, "{}", around(&floor));
        // From below it is in front of the box, which is still seen through it.
        let (bare, floor) = from(-0.6);
        let (a, b) = (at(&bare, 60, 62), at(&floor, 60, 62));
        assert!(b[1] > a[1] + 20 && b[2] > 40 && b[3] == 255, "{a:?} {b:?}");
    }

    /// The triangles of a box, from the centre and half its side.
    fn block(centre: V3, half: f32, color: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        for axis in 0..3 {
            for side in [-1i8, 1] {
                let s = f32::from(side);
                let point = |(u, v): (f32, f32)| {
                    let mut p = [0f32; 3];
                    // Counterclockwise from outside.
                    (p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3]) = (s, u * s, v);
                    [0, 1, 2].map(|c| centre[c] + p[c] * half)
                };
                let mut n = [0i8; 3];
                n[axis] = side * 127;
                let c = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(point);
                for t in [[0, 1, 2], [0, 2, 3]] {
                    out.extend(t.iter().flat_map(|i| c[*i]).flat_map(f32::to_le_bytes));
                    out.extend([n; 3].as_flattened().iter().map(|c| *c as u8));
                    out.extend([color; 3].as_flattened());
                    out.extend([0u8; 24]);
                    out.extend(u32::MAX.to_le_bytes());
                }
            }
        }
        out
    }

    /// A group with a blue box of side 4 and, in the middle of it, a red one of side 2.
    fn nested() -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(24u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(block([5.0; 3], 2.0, [0, 0, 255]));
        out.extend(block([5.0; 3], 1.0, [255, 0, 0]));
        out.extend(PARTS);
        out.extend(b"\x02mm");
        out.extend(3u32.to_le_bytes());
        for (parent, count, name) in [(u32::MAX, 0u32, "All"), (0, 12, "Shell"), (0, 12, "Core")] {
            out.extend(parent.to_le_bytes());
            out.extend(count.to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
        }
        out
    }

    #[test]
    fn parts_are_named_hidden_and_measured() {
        let scene = Scene::read(&nested()).unwrap();
        let names: Vec<_> = scene.parts().iter().map(|p| (p.name.as_str(), p.depth)).collect();
        assert_eq!(names, [("All", 0), ("Shell", 1), ("Core", 1)]);
        assert_eq!(scene.unit, "mm");
        let mut view = View::default();
        let all = scene.measure(&view).unwrap();
        assert_eq!((all.size, all.triangles), ([4.0; 3], 24));
        view.hidden = scene.within(1);
        assert_eq!(view.hidden, [false, true, false]);
        let core = scene.measure(&view).unwrap();
        assert_eq!((core.size, core.triangles), ([2.0; 3], 12));
        assert!((core.volume.unwrap() - 8.0).abs() < 1e-4, "{core:?}");
        let img = scene.draw(&Camera::default(), &LOOK, &view);
        assert!(at(&img, 60, 50)[0] > 80 && at(&img, 60, 50)[2] < 60);
        view.hidden = scene.within(0);
        assert_eq!(view.hidden, [true; 3]);
        assert!(scene.measure(&view).is_none());
        let img = scene.draw(&Camera::default(), &LOOK, &view);
        assert!(img.iter().all(|v| *v == 0));
        // One of the first format has no parts, and is measured too.
        let plain = Scene::read(&cube()).unwrap();
        assert!(plain.parts().is_empty());
        assert_eq!(plain.measure(&View::default()).unwrap().size, [2.0; 3]);
    }

    #[test]
    fn with_a_hole_there_is_no_volume() {
        let mut open = MAGIC.to_vec();
        open.extend(10u32.to_le_bytes());
        open.extend(0u32.to_le_bytes());
        let faces = block([0.0; 3], 1.0, [9; 3]);
        // Without its last side.
        open.extend(&faces[..10 * TRIANGLE]);
        let scene = Scene::read(&open).unwrap();
        assert_eq!(scene.measure(&View::default()).unwrap().volume, None);
    }

    #[test]
    fn a_cut_shows_what_is_inside() {
        let scene = Scene::read(&nested()).unwrap();
        let red = |p: [u8; 4]| p[0] > p[2] && p[3] == 255;
        let blue = |p: [u8; 4]| p[2] > p[0] && p[3] == 255;
        for (axis, camera) in [
            (
                2,
                Camera {
                    yaw: 0.0,
                    pitch: 1.5,
                    ..Camera::default()
                },
            ),
            (
                2,
                Camera {
                    yaw: 0.7,
                    pitch: 1.2,
                    ..Camera::default()
                },
            ),
            (
                1,
                Camera {
                    yaw: 0.0,
                    pitch: 0.1,
                    ..Camera::default()
                },
            ),
        ] {
            let mut view = View::default();
            assert!(blue(at(&scene.draw(&camera, &LOOK, &view), 60, 50)));
            // Y grows away from who looks.
            view.cut = Some(Cut {
                axis,
                at: 0.5,
                flip: axis == 1,
            });
            let img = scene.draw(&camera, &LOOK, &view);
            assert!(red(at(&img, 60, 50)), "{axis} {:?}", at(&img, 60, 50));
            // The shell is full around the core, without a single hole.
            let across: Vec<_> = (0..120).map(|x| at(&img, x, 50)).collect();
            let solid = |p: &[u8; 4]| p[3] == 255;
            let (first, last) = (across.iter().position(solid), across.iter().rposition(solid));
            let across = &across[first.unwrap()..=last.unwrap()];
            assert!(across.iter().all(solid));
            assert!(across.iter().filter(|p| red(**p)).count() > 12, "{axis}");
            assert!(across.iter().filter(|p| blue(**p)).count() > 12, "{axis}");
            assert_eq!(scene.cut_at(&view.cut.unwrap()), 5.0);
            // From the other side there is nothing cut to see.
            view.cut = Some(Cut {
                axis,
                at: 0.5,
                flip: axis != 1,
            });
            assert!(blue(at(&scene.draw(&camera, &LOOK, &view), 60, 50)));
        }
        // Beyond everything it takes nothing away, and at the other end all of it.
        let mut view = View {
            cut: Some(Cut {
                axis: 0,
                at: 1.0,
                flip: false,
            }),
            ..View::default()
        };
        let whole = scene.draw(&Camera::default(), &LOOK, &View::default());
        assert_eq!(
            at(&scene.draw(&Camera::default(), &LOOK, &view), 60, 50),
            at(&whole, 60, 50)
        );
        view.wires = true;
        assert_ne!(scene.draw(&Camera::default(), &LOOK, &view), whole);
    }

    #[test]
    fn damaged_parts() {
        let good = nested();
        for end in 1..57 {
            assert!(Scene::read(&good[..good.len() - end]).is_none(), "{end}");
        }
        let at = good.windows(8).position(|w| w == PARTS).unwrap() + 11;
        // How many there are, and the one each is in: itself, or one after it.
        for (place, value) in [
            (at, 0),
            (at, u32::MAX),
            (at + 4, 0),
            (at + 4, 2),
            (at + 8, 1),
            (at + 8, u32::MAX),
        ] {
            let mut bad = good.clone();
            bad[place..place + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Scene::read(&bad).is_none(), "{place} {value}");
        }
    }

    /// Run by hand: `cargo test --release -p ferret-core how_long -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure"]
    fn how_long_it_takes() {
        let count = 60usize;
        let mut file = MAGIC.to_vec();
        file.extend(((count * count * count * 12 / 8) as u32).to_le_bytes());
        file.extend(0u32.to_le_bytes());
        for i in 0..count * count * count / 8 {
            let at = |n: usize| (i / n % (count / 2)) as f32 * 3.0;
            file.extend(block([at(1), at(30), at(900)], 1.0, [90, 140, 200]));
        }
        let start = std::time::Instant::now();
        let scene = Scene::read(&file).unwrap();
        println!("{} triangles read in {:?}", scene.triangles(), start.elapsed());
        let look = Look {
            width: 1400,
            height: 900,
            smooth: 2,
            floor: Some([90; 3]),
        };
        let cut = Some(Cut {
            axis: 0,
            at: 0.52,
            flip: false,
        });
        for (what, view) in [
            ("plain", View::default()),
            (
                "wires",
                View {
                    wires: true,
                    ..View::default()
                },
            ),
            ("cut", View { cut, ..View::default() }),
        ] {
            let start = std::time::Instant::now();
            for _ in 0..5 {
                scene.draw(&Camera::default(), &look, &view);
            }
            println!("{what}: {:?}", start.elapsed() / 5);
        }
    }

    #[test]
    fn damaged_files() {
        let good = cube();
        assert!(Scene::read(&good[..good.len() - 1]).is_none());
        assert!(Scene::read(b"FERRET3D").is_none());
        let mut endless = good.clone();
        endless[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Scene::read(&endless).is_none());
        let mut nowhere = good;
        nowhere[16..20].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Scene::read(&nowhere).is_none());
    }
}
