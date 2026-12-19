//! Draws the audio visualizer straight into pixels, which is several times cheaper than asking Direct2D 30 times a
//! second. Only the left half is worked out; the right half is its mirror image.

use crate::spectrum::{BARS, Bars};
use deskspace_core::config::{Shape, Sound};

/// Blue, green, red and alpha, with the colours already multiplied by alpha.
pub type Pixel = [u8; 4];

pub struct Look {
    pub color: u32,
    /// Pixels for each unit at 100% scaling.
    pub scale: f32,
    /// 0 to 1.
    pub shadow: f32,
    /// No half-covered edge pixels.
    pub hard: bool,
}

/// The sound at one moment.
struct Wave<'a> {
    bars: &'a Bars,
    jitter: f32,
    seconds: f64,
}

/// Anything from -1 to 1, always the same for the same two numbers.
fn chance(a: i64, b: i64) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x = (x ^ x >> 31).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((x ^ x >> 29) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// Chance at points `apart` from each other, with straight lines between them.
fn jagged(far: f32, apart: f32, roll: i64) -> f32 {
    let at = far / apart;
    let (from, part) = (at.floor(), at.fract());
    chance(from as i64, roll) * (1.0 - part) + chance(from as i64 + 1, roll) * part
}

impl Wave<'_> {
    /// How loud it is at `x` along the figure, 0 (bass, in the centre) to 1 (treble, at both ends).
    fn loud(&self, x: f32) -> f32 {
        let at = x * (BARS - 1) as f32;
        // A soft average of nearby bars, mirrored at the centre so there is no kink there.
        let (mut sum, mut all) = (0.0, 0.0);
        for (i, bar) in self.bars.iter().enumerate() {
            let near = |d: f32| (-d * d / 1.5).exp();
            let weight = near(i as f32 - at) + near(i as f32 + at);
            sum += bar * weight;
            all += weight;
        }
        (sum / all).powf(1.4) * (1.0 - x * x)
    }

    /// Waves running outwards, -1 to 1, `far` from the centre at 100% scaling. The more jitter, the quicker they are and
    /// the more of them is chance. Each `lane` has waves of its own.
    fn ripple(&self, far: f32, lane: i64) -> f32 {
        // Rounded off at the centre, where it changes direction.
        let (out, t) = ((far * far + 900.0).sqrt() as f64, self.seconds - lane as f64 * 0.09);
        let wave = |long: f64, speed: f64| (out / long - t * speed + lane as f64 * 0.8).sin() as f32;
        let smooth = wave(38.0, 4.0) * 0.65 + wave(61.0, 2.6) * 0.35;
        if self.jitter == 0.0 {
            return (1.3 * smooth).tanh();
        }
        let quick = wave(15.0, 11.0) * 0.6 + wave(27.0, 7.0) * 0.4;
        let roll = |a_second: f64| (t * a_second).floor() as i64 * 8 + lane;
        // Large twitches that last two frames, and small ones that are new each time.
        let nervous = jagged(far, 16.0, roll(15.0)) * 0.6 + jagged(far, 8.0, roll(30.0)) * 0.9;
        let j = self.jitter;
        // Mixed waves partly cancel out, so they are made larger again, and bent so they never pass 1.
        (((1.0 - j) * smooth + 0.5 * j * quick + 0.85 * j * nervous) * (1.3 + 1.3 * j)).tanh()
    }

    /// How tall it is at a point, 0 to 1, for shapes that grow both ways from the middle.
    fn tall(&self, far: f32, x: f32) -> f32 {
        let moves = 0.18 + 0.2 * self.jitter;
        self.loud(x) * (1.0 - moves + moves * self.ripple(far, 0))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Stroke,
    /// What is around a stroke that glows. It is soft, so it is drawn small and then enlarged.
    Glow,
    /// The stroke in the middle of that.
    Core,
}

/// How many times smaller the glow is drawn.
const SMALLER: usize = 4;

/// What to leave at each distance from the middle of a stroke, in eighths of a pixel.
struct Pen(Vec<Pixel>);

impl Pen {
    fn new(look: &Look, thick: f32, alpha: f32, part: Part) -> Self {
        let k = look.scale;
        let half = (thick * k / 2.0).max(0.5);
        let glow = part == Part::Glow;
        let reach = half + [3.5 * k, 16.0 * k, 0.5][part as usize];
        let color = [0, 8, 16].map(|s| (look.color >> s & 255) as f32);
        Self(
            (0..(reach * 8.0) as usize)
                .map(|i| {
                    let d = (i as f32 + 0.5) / 8.0;
                    let core = if glow { 0.0 } else if look.hard { (d <= half) as u8 as f32 } else { (half + 0.5 - d).clamp(0.0, 1.0) } * alpha;
                    let fade = |long: f32| (1.0 - (d - half).max(0.0) / (long * k)).clamp(0.0, 1.0);
                    let halo = if glow { fade(16.0).powi(3) * 0.5 * alpha } else { 0.0 };
                    let dark = if part == Part::Core { 0.0 } else { fade(3.5).powi(2) * 0.7 * look.shadow * alpha };
                    let lit = core + halo * (1.0 - core);
                    let all = lit + dark * (1.0 - lit);
                    let [b, g, r] = color.map(|c| (c * lit) as u8);
                    [b, g, r, (all * 255.0) as u8]
                })
                .collect(),
        )
    }
}

struct Half<'a> {
    bits: &'a mut [Pixel],
    /// Of the whole bitmap, and how much of it is drawn.
    row: usize,
    w: usize,
    h: usize,
}

impl Half<'_> {
    /// Strokes don't add up where they meet: whichever covers a pixel most has it.
    fn stroke(&mut self, a: (f32, f32), b: (f32, f32), pen: &Pen) {
        let reach = pen.0.len() as f32 / 8.0;
        let ((dx, dy), most) = ((b.0 - a.0, b.1 - a.1), reach * reach);
        let each = 1.0 / (dx * dx + dy * dy).max(1e-9);
        let range = |p: f32, q: f32, end: usize| {
            ((p.min(q) - reach).max(0.0) as usize).min(end)..((p.max(q) + reach).max(0.0) as usize + 1).min(end)
        };
        let across = range(a.0, b.0, self.w);
        for y in range(a.1, b.1, self.h) {
            let py = y as f32 + 0.5 - a.1;
            for (x, to) in across.clone().zip(&mut self.bits[y * self.row..][across.clone()]) {
                let px = x as f32 + 0.5 - a.0;
                let t = ((px * dx + py * dy) * each).clamp(0.0, 1.0);
                let (ox, oy) = (px - t * dx, py - t * dy);
                let far = ox * ox + oy * oy;
                if far < most {
                    let new = pen.0[((far.sqrt() * 8.0) as usize).min(pen.0.len() - 1)];
                    if new[3] > to[3] {
                        *to = new;
                    }
                }
            }
        }
    }

    fn path(&mut self, points: &[(f32, f32)], pen: &Pen) {
        for p in points.windows(2) {
            self.stroke(p[0], p[1], pen);
        }
    }

    /// Fills between a path and its reflection in the middle, stronger towards the middle.
    fn fill(&mut self, points: &[(f32, f32)], color: u32) {
        let middle = self.h as f32 / 2.0;
        for p in points.windows(2) {
            // Paths run from the centre out, which is right to left.
            for x in p[1].0.max(0.0) as usize..(p[0].0.ceil() as usize).min(self.w) {
                let part = (x as f32 + 0.5 - p[1].0) / (p[0].0 - p[1].0);
                let tall = (middle - (p[1].1 + (p[0].1 - p[1].1) * part.clamp(0.0, 1.0))).abs();
                for y in (middle - tall).max(0.0) as usize..((middle + tall) as usize).min(self.h) {
                    let off = (y as f32 + 0.5 - middle).abs() / tall.max(1.0);
                    let alpha = 0.62 - 0.4 * off.min(1.0);
                    let part = |s: u32| ((color >> s & 255) as f32 * alpha) as u8;
                    self.bits[y * self.row + x] = [part(0), part(8), part(16), (alpha * 255.0) as u8];
                }
            }
        }
    }
}

/// Draws into a `w` by `h` bitmap that is see-through.
pub fn draw(bits: &mut [Pixel], (w, h): (usize, usize), sound: &Sound, look: &Look, bars: &Bars, seconds: f64) {
    if !sound.glow {
        return figure(bits, (w, h), sound, look, bars, seconds, Part::Stroke);
    }
    figure(bits, (w, h), sound, look, bars, seconds, Part::Core);
    let (sw, sh) = (w.div_ceil(SMALLER).max(2), h.div_ceil(SMALLER).max(2));
    let (dx, dy) = (sw as f32 / w as f32, sh as f32 / h as f32);
    let mut small = vec![[0; 4]; sw * sh];
    figure(&mut small, (sw, sh), sound, &Look { scale: look.scale * dx, ..*look }, bars, seconds, Part::Glow);
    // The pixel before a place, and how far it is to the next one.
    let between = |i: usize, d: f32, n: usize| {
        let at = ((i as f32 + 0.5) * d - 0.5).clamp(0.0, (n - 1) as f32 - 0.001);
        (at as usize, at.fract())
    };
    let columns: Vec<_> = (0..w.div_ceil(2)).map(|x| between(x, dx, sw)).collect();
    let mut line = vec![[0.0f32; 4]; sw];
    for (y, row) in bits.chunks_exact_mut(w).enumerate() {
        let (above, part) = between(y, dy, sh);
        for (x, to) in line.iter_mut().enumerate() {
            let (a, b) = (small[above * sw + x], small[(above + 1) * sw + x]);
            *to = std::array::from_fn(|c| a[c] as f32 + (b[c] as f32 - a[c] as f32) * part);
        }
        for (x, &(left, part)) in columns.iter().enumerate() {
            let (a, b) = (line[left], line[left + 1]);
            if a[3] + b[3] > 0.0 {
                let under = 1.0 - row[x][3] as f32 / 255.0;
                let to: Pixel = std::array::from_fn(|c| row[x][c] + ((a[c] + (b[c] - a[c]) * part) * under) as u8);
                (row[x], row[w - 1 - x]) = (to, to);
            }
        }
    }
}

fn figure(bits: &mut [Pixel], (w, h): (usize, usize), sound: &Sound, look: &Look, bars: &Bars, seconds: f64, part: Part) {
    let k = look.scale;
    let wave = Wave { bars, jitter: sound.jitter, seconds };
    let (centre, middle) = (w as f32 / 2.0, h as f32 / 2.0);
    let wide = centre / k;
    let thick = sound.thickness;
    // How far it may go, so that round ends and their shadow stay whole.
    let room = (middle - (thick / 2.0 + 3.0) * k).max(1.0);
    // Dimmer while nothing plays.
    let alpha = 0.5 + 0.46 * (bars.iter().fold(0.0f32, |a, &b| a.max(b)) * 3.0).min(1.0);
    let pen = |alpha| Pen::new(look, thick, alpha, part);
    let mut half = Half { bits, row: w, w: w.div_ceil(2), h };

    // From the mirror image of the first point, so nothing is missing at the centre.
    let path = |step: f32, up: &dyn Fn(f32, f32) -> f32| -> Vec<(f32, f32)> {
        (-1..=(wide / step).ceil() as i32)
            .map(|i| {
                let far = i.abs() as f32 * step;
                (centre - i as f32 * step * k, middle - up(far, (far / wide).min(1.0)) * room)
            })
            .collect()
    };
    match sound.shape {
        Shape::Line => half.path(&path(4.0, &|far, x| wave.loud(x) * wave.ripple(far, 0)), &pen(alpha)),
        Shape::Ribbons => {
            for lane in [3, 2, 1, 0] {
                let part = 1.0 - 0.17 * lane as f32;
                let up = |far, x| wave.loud(x) * part * wave.ripple(far, lane);
                half.path(&path(4.0, &up), &pen(alpha * [1.0, 0.55, 0.36, 0.22][lane as usize]));
            }
        }
        Shape::Wave => {
            let edge = path(4.0, &|far, x| wave.tall(far, x));
            if part != Part::Glow {
                half.fill(&edge, look.color);
            }
            let pen = pen(alpha);
            half.path(&edge, &pen);
            let below: Vec<_> = edge.iter().map(|&(x, y)| (x, 2.0 * middle - y)).collect();
            half.path(&below, &pen);
        }
        Shape::Bars => {
            let (step, pen) = (thick + 3.5, pen(alpha));
            for i in 0..(wide / step) as i32 {
                let far = (i as f32 + 0.5) * step;
                let (x, up) = (centre - far * k, wave.tall(far, far / wide) * room);
                half.stroke((x, middle - up), (x, middle + up), &pen);
            }
        }
        Shape::Dots => {
            let (round, step) = (thick * 1.4, thick * 1.4 + 3.5);
            let rows = (room / k / step) as i32;
            // Fainter further out, as on an old level meter.
            let pens: Vec<_> = (0..=rows)
                .map(|r| Pen::new(look, round, alpha * (1.0 - 0.6 * r as f32 / rows.max(1) as f32), part))
                .collect();
            for i in 0..(wide / step) as i32 {
                let far = (i as f32 + 0.5) * step;
                let (x, lit) = (centre - far * k, (wave.tall(far, far / wide) * rows as f32).round() as i32);
                for r in -lit..=lit {
                    let at = (x, middle + r as f32 * step * k);
                    half.stroke(at, at, &pens[r.unsigned_abs() as usize]);
                }
            }
        }
    }

    // Both ends fade out, then the mirror image.
    let fade = w as f32 * 0.12;
    for row in bits.chunks_exact_mut(w) {
        for (x, p) in row.iter_mut().take(fade as usize).enumerate() {
            let part = x as f32 / fade;
            *p = p.map(|c| (c as f32 * part) as u8);
        }
        for x in 0..w / 2 {
            row[w - 1 - x] = row[x];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_symmetric_and_rests_flat() {
        let loud: Bars = std::array::from_fn(|i| 1.0 - i as f32 / BARS as f32);
        let (w, h) = (600, 100);
        for shape in [Shape::Line, Shape::Ribbons, Shape::Bars, Shape::Dots, Shape::Wave] {
            for (jitter, hard) in [(0.0, false), (0.6, false), (1.0, true)] {
                let sound = Sound { shape, jitter, glow: hard, ..Default::default() };
                let look = Look { color: 0x60CDFF, scale: 1.0, shadow: 0.5, hard };
                let drawn = |bars, seconds| {
                    let mut bits = vec![[0u8; 4]; w * h];
                    draw(&mut bits, (w, h), &sound, &look, bars, seconds);
                    bits
                };
                // The furthest row from the middle that has something in it.
                let reach = |bits: &[Pixel]| {
                    let far = |(i, p): (usize, &Pixel)| if p[3] > 140 { (i / w).abs_diff(h / 2) } else { 0 };
                    bits.iter().enumerate().map(far).max().unwrap()
                };
                let now = drawn(&loud, 1.5);
                for row in now.chunks(w) {
                    assert!((0..w / 2).all(|x| row[x] == row[w - 1 - x]), "{shape:?}");
                }
                assert!((15..h / 2).contains(&reach(&now)), "{shape:?} {}", reach(&now));
                assert!(now != drawn(&loud, 1.6), "{shape:?} moves");
                let rest = drawn(&[0.0; BARS], 1.5);
                assert!(rest == drawn(&[0.0; BARS], 1.6) && reach(&rest) <= 3, "{shape:?} {}", reach(&rest));
            }
        }
    }

    #[test]
    fn jitter_makes_it_nervous() {
        let bars = [0.8; BARS];
        // How much the line changes from point to point, and how much from one frame to the next.
        let restless = |jitter| {
            let up = |far: f32, seconds| Wave { bars: &bars, jitter, seconds }.ripple(far, 0);
            (0..100).map(|i| 4.0 * i as f32).fold((0.0, 0.0), |(along, over), far| {
                let now = up(far, 2.0);
                (along + (up(far + 4.0, 2.0) - now).abs(), over + (up(far, 2.034) - now).abs())
            })
        };
        let (calm, lively, wild) = (restless(0.0), restless(0.6), restless(1.0));
        assert!(lively.0 > 2.0 * calm.0 && lively.1 > 2.0 * calm.1, "{calm:?} {lively:?}");
        assert!(wild.0 > lively.0 && wild.1 > lively.1, "{lively:?} {wild:?}");
    }
}
