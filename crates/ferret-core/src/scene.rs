//! A solid that a plugin gives as triangles, drawn without a graphics card from wherever it
//! is looked at, over the floor it stands on.
//!
//! The file (little-endian): `FERRET3D`, the number of triangles and of textures as `u32`;
//! each texture as width, height and its RGBA pixels; and each triangle as three positions
//! (`f32`, Z up), three normals (`i8`), three RGB colors, three places in the texture (`f32`,
//! from the top left) and the number of its texture (`u32::MAX` for none).
use std::path::Path;

type V3 = [f32; 3];

pub const MAGIC: &[u8; 8] = b"FERRET3D";
pub const MAX_TRIANGLES: usize = 1_500_000;
const MAX_TEXTURES: usize = 64;
const MAX_TEXTURE_SIDE: usize = 4096;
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

pub struct Scene {
    triangles: Vec<Triangle>,
    textures: Vec<Texture>,
    centre: V3,
    /// From the centre to the farthest point.
    radius: f32,
    /// The lowest point, from the centre.
    low: f32,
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
        if b.0.len() != count * TRIANGLE {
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
        let centre: V3 = std::array::from_fn(|c| low[c] / 2.0 + high[c] / 2.0);
        let mut radius = 0f32;
        for p in triangles.iter_mut().flat_map(|t| &mut t.points) {
            *p = std::array::from_fn(|c| p[c] - centre[c]);
            radius = radius.max(dot(*p, *p).sqrt());
        }
        (radius.is_finite() && radius > 0.0).then_some(Self {
            triangles,
            textures,
            centre,
            radius,
            low: low[2] - centre[2],
        })
    }

    pub fn triangles(&self) -> usize {
        self.triangles.len()
    }

    /// The picture as RGBA, clear where there is nothing.
    pub fn draw(&self, camera: &Camera, look: &Look) -> Vec<u8> {
        let smooth = look.smooth.max(1);
        let (width, height) = (look.width * smooth, look.height * smooth);
        let mut out = vec![0u8; look.width * look.height * 4];
        if out.is_empty() {
            return out;
        }
        let eye = Eye::new(self, camera, width, height);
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
                let (eye, placed) = (&eye, &placed);
                scope.spawn(move || self.strip(eye, placed, i * rows * smooth, smooth, look, strip));
            }
        });
        out
    }

    /// Some rows of the picture, from the one `top` down.
    fn strip(&self, eye: &Eye, placed: &[[V3; 3]], top: usize, smooth: usize, look: &Look, out: &mut [u8]) {
        let width = look.width * smooth;
        let height = out.len() / 4 / look.width * smooth;
        let mut near = vec![f32::MIN; width * height];
        let mut color = vec![[0f32; 3]; width * height];
        let (y0, y1) = (top as f32, (top + height) as f32);
        for (t, [a, b, c]) in self.triangles.iter().zip(placed) {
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
            let mut normals: Option<[V3; 3]> = None;
            for y in first..last {
                let py = y as f32 + y0 + 0.5;
                for x in left..right {
                    let px = x as f32 + 0.5;
                    let u = ((c[0] - b[0]) * (py - b[1]) - (c[1] - b[1]) * (px - b[0])) / area;
                    let v = ((a[0] - c[0]) * (py - c[1]) - (a[1] - c[1]) * (px - c[0])) / area;
                    let w = 1.0 - u - v;
                    if u < 0.0 || v < 0.0 || w < 0.0 {
                        continue;
                    }
                    let z = a[2] * u + b[2] * v + c[2] * w;
                    let at = y * width + x;
                    if z <= near[at] {
                        continue;
                    }
                    let Some(paint) = self.color(t, [u, v, w]) else {
                        continue;
                    };
                    let [p, q, r] =
                        *normals.get_or_insert_with(|| t.normals.map(|n| eye.turn(n.map(|c| f32::from(c) / 127.0))));
                    let n = unit(std::array::from_fn(|k| p[k] * u + q[k] * v + r[k] * w));
                    near[at] = z;
                    color[at] = light(paint, n);
                }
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

    /// How much of the floor is seen at a pixel, and how near it is.
    fn floor(&self, scene: &Scene, px: f32, py: f32) -> (f32, f32) {
        let ((sin, cos), (up, along)) = (self.yaw, self.pitch);
        // From its edge it is only a line.
        if up.abs() < 0.03 {
            return (0.0, f32::MIN);
        }
        let (x, down) = ((px - self.centre[0]) / self.scale, (py - self.centre[1]) / self.scale);
        // A little under the solid, not to be mixed with its base.
        let z = scene.low - scene.radius * 0.004;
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
        assert_eq!((scene.triangles(), scene.low), (12, -1.0));
        let seen = |pitch| {
            let camera = Camera {
                pitch,
                ..Camera::default()
            };
            at(&scene.draw(&camera, &LOOK), 60, 50)
        };
        let (above, below) = (seen(1.5), seen(-1.5));
        assert!(above[0] > 100 && above[2] < 80 && above[3] == 255, "{above:?}");
        assert!(below[2] > 100 && below[0] < 80 && below[3] == 255, "{below:?}");
        // It is never cut, whichever way it is turned.
        for i in 0..30 {
            let mut camera = Camera::default();
            camera.drag(i as f32 * 0.13, i as f32 * 0.09 - 1.0);
            let img = scene.draw(&camera, &LOOK);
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
            (scene.draw(&camera, &LOOK), scene.draw(&camera, &look))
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
