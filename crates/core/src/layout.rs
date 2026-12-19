//! Where monitors are in the room (millimetres) against where Windows thinks they are (pixels).

use crate::Monitor;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Px {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Px {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub px: Px,
    pub mm: Rect,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Where a cursor going `from` -> `to` (pixels) should really land. None: let Windows move it.
pub fn cross(zones: &[Zone], from: (i32, i32), to: (i32, i32)) -> Option<(i32, i32)> {
    let cur = zones.iter().find(|z| z.px.contains(from))?;
    if cur.px.contains(to) {
        return None;
    }
    let (p, m) = (cur.px, cur.mm);
    let (dx, dy) = ((to.0 - from.0) as f64, (to.1 - from.1) as f64);
    // Each edge the move goes past, with how far along the move that happens.
    let mut exits = [None, None];
    if to.0 < p.x {
        exits[0] = Some(((p.x - from.0) as f64 / dx, Side::Left));
    } else if to.0 >= p.right() {
        exits[0] = Some(((p.right() - 1 - from.0) as f64 / dx, Side::Right));
    }
    if to.1 < p.y {
        exits[1] = Some(((p.y - from.1) as f64 / dy, Side::Top));
    } else if to.1 >= p.bottom() {
        exits[1] = Some(((p.bottom() - 1 - from.1) as f64 / dy, Side::Bottom));
    }
    if let [Some(a), Some(b)] = exits
        && b.0 < a.0
    {
        exits.swap(0, 1);
    }

    for (t, side) in exits.into_iter().flatten() {
        let horizontal = matches!(side, Side::Left | Side::Right);
        // Physical position along the edge where the cursor leaves.
        let along = if horizontal {
            m.y + (from.1 as f64 + dy * t - p.y as f64 + 0.5) * m.h / p.h as f64
        } else {
            m.x + (from.0 as f64 + dx * t - p.x as f64 + 0.5) * m.w / p.w as f64
        };
        let gap = |z: &Zone| match side {
            Side::Left => m.x - z.mm.right(),
            Side::Right => z.mm.x - m.right(),
            Side::Top => m.y - z.mm.bottom(),
            Side::Bottom => z.mm.y - m.bottom(),
        };
        // How far past the end of a monitor the cursor leaves; 0 when that monitor is straight across.
        let aside = |z: &Zone| {
            let (start, end) = if horizontal { (z.mm.y, z.mm.bottom()) } else { (z.mm.x, z.mm.right()) };
            (start - along).max(along - end).max(0.0)
        };
        let next = zones
            .iter()
            .filter(|z| z.px != p)
            // A slight overlap from imprecise placement still counts as "next to".
            .filter(|z| gap(z) > -(if horizontal { z.mm.w } else { z.mm.h }) / 2.0)
            .min_by(|a, b| aside(a).total_cmp(&aside(b)).then(gap(a).total_cmp(&gap(b))));
        if let Some(z) = next {
            let q = z.px;
            let y = q.y + ((along - z.mm.y) * q.h as f64 / z.mm.h) as i32;
            let x = q.x + ((along - z.mm.x) * q.w as f64 / z.mm.w) as i32;
            return Some(match side {
                Side::Left => (q.right() - 1, y.clamp(q.y, q.bottom() - 1)),
                Side::Right => (q.x, y.clamp(q.y, q.bottom() - 1)),
                Side::Top => (x.clamp(q.x, q.right() - 1), q.bottom() - 1),
                Side::Bottom => (x.clamp(q.x, q.right() - 1), q.y),
            });
        }
    }
    // No monitor lies that way: slide along the edge.
    Some((to.0.clamp(p.x, p.right() - 1), to.1.clamp(p.y, p.bottom() - 1)))
}

/// How the picture sits behind the monitors: zoom 1 just covers them all, pan -1..1 uses the spare picture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Framing {
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

impl Default for Framing {
    fn default() -> Self {
        Self { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 }
    }
}

/// The smallest rectangle, in millimetres, around every monitor.
pub fn bounds(rects: impl IntoIterator<Item = Rect>) -> Rect {
    rects
        .into_iter()
        .reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
        })
        .unwrap_or_default()
}

/// How a monitor is turned around its middle, in degrees. All 0: flat, facing straight ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Angle {
    /// Above 0 its right edge is nearer to you, below 0 its left edge.
    pub turn: f64,
    /// Above 0 its top leans away from you, like a laptop's.
    pub tilt: f64,
    /// Clockwise, as you see it.
    pub lean: f64,
}

/// Rows of a matrix for (x, y, 1). Divide by the third result.
pub type Glass = [[f64; 3]; 3];

/// A usual distance from eyes to screen, in mm.
pub const DISTANCE: f64 = 600.0;

/// Which point of the flat wall at `place` is seen through a point of the monitor there, from `eye`.
/// Both points are parts (0..1) of the monitor's width and height. Places are in mm, z towards the viewer.
pub fn glass(place: Rect, angle: Angle, eye: [f64; 3]) -> Glass {
    if angle == Angle::default() {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let [turn, tilt, lean] = [angle.turn, angle.tilt, angle.lean].map(|a| a.to_radians().sin_cos());
    let turned = |x: f64, y: f64| {
        let (x, y) = (x * lean.1 - y * lean.0, x * lean.0 + y * lean.1);
        let (y, z) = (y * tilt.1, y * tilt.0);
        [x * turn.1 - z * turn.0, y, x * turn.0 + z * turn.1]
    };
    let (right, down) = (turned(place.w, 0.0), turned(0.0, place.h));
    // Its top left corner, seen from the eye.
    let from = |i: usize, middle: f64| middle - (right[i] + down[i]) / 2.0;
    let corner = [from(0, place.x + place.w / 2.0 - eye[0]), from(1, place.y + place.h / 2.0 - eye[1]), from(2, 0.0)];
    // An eye closer than the nearest corner would see it inside out.
    let away = eye[2].max((right[2].abs() + down[2].abs()) / 2.0 + 50.0);
    let depth = [-right[2] / away, -down[2] / away, 1.0 - corner[2] / away];
    let row = |i: usize, start: f64, size: f64| {
        let flat = [right[i], down[i], corner[i]];
        std::array::from_fn(|k| (flat[k] + (eye[i] - start) * depth[k]) / size)
    };
    [row(0, place.x, place.w), row(1, place.y, place.h), depth]
}

pub fn through(g: &Glass, p: [f64; 2]) -> [f64; 2] {
    let [x, y, w] = g.map(|r| r[0] * p[0] + r[1] * p[1] + r[2]);
    [x / w, y / w]
}

/// From a point of the flat wall back to the monitor's own.
pub fn inverse(g: &Glass) -> Glass {
    let minor = |r: usize, c: usize| {
        let (a, b, x, y) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
        g[a][x] * g[b][y] - g[a][y] * g[b][x]
    };
    let whole: f64 = (0..3).map(|c| g[0][c] * minor(0, c)).sum();
    std::array::from_fn(|r| std::array::from_fn(|c| minor(c, r) / whole))
}

/// The part of the flat wall all monitors together show to someone in front of its middle.
pub fn canvas(mons: &[Monitor]) -> Rect {
    let mut all = bounds(mons.iter().map(|m| m.mm));
    if mons.iter().all(|m| m.angle == Angle::default()) {
        return all;
    }
    // What is seen depends on where the middle is, and that on what is seen. It settles quickly.
    for _ in 0..8 {
        let eye = [all.x + all.w / 2.0, all.y + all.h / 2.0, DISTANCE];
        let seen = mons.iter().flat_map(|m| {
            let g = glass(m.mm, m.angle, eye);
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|p| {
                let [x, y] = through(&g, p);
                Rect { x: m.mm.x + x * m.mm.w, y: m.mm.y + y * m.mm.h, w: 0.0, h: 0.0 }
            })
        });
        all = bounds(mons.iter().map(|m| m.mm).chain(seen));
    }
    all
}

/// The part of the picture (0..1 of its width and height) one monitor shows.
pub fn crop(canvas: Rect, monitor: Rect, picture: (f64, f64), framing: Framing) -> Rect {
    let mm_per_px = (canvas.w / picture.0).max(canvas.h / picture.1) * framing.zoom.max(1.0);
    // The whole picture's size in the room.
    let (w, h) = (picture.0 * mm_per_px, picture.1 * mm_per_px);
    let left = (w - canvas.w) / 2.0 * (1.0 + framing.pan_x.clamp(-1.0, 1.0));
    let top = (h - canvas.h) / 2.0 * (1.0 + framing.pan_y.clamp(-1.0, 1.0));
    Rect {
        x: (left + monitor.x - canvas.x) / w,
        y: (top + monitor.y - canvas.y) / h,
        w: monitor.w / w,
        h: monitor.h / h,
    }
}

/// A first guess: keep Windows' arrangement, but at each monitor's real size.
pub fn arrange(mons: &mut [Monitor]) {
    let Some(first) = mons.iter().position(|m| m.primary).or((!mons.is_empty()).then_some(0)) else { return };
    let mut placed = vec![first];
    (mons[first].mm.x, mons[first].mm.y) = (0.0, 0.0);
    while placed.len() < mons.len() {
        let touching = (0..mons.len()).filter(|i| !placed.contains(i)).find_map(|i| {
            let u = &mons[i];
            placed.iter().find_map(|&j| {
                let p = &mons[j];
                let along_y = p.mm.y + (u.px.y - p.px.y) as f64 * p.mm.h / p.px.h as f64;
                let along_x = p.mm.x + (u.px.x - p.px.x) as f64 * p.mm.w / p.px.w as f64;
                let side_by_side = u.px.y < p.px.bottom() && u.px.bottom() > p.px.y;
                let stacked = u.px.x < p.px.right() && u.px.right() > p.px.x;
                if side_by_side && u.px.right() == p.px.x {
                    Some((i, p.mm.x - u.mm.w, along_y))
                } else if side_by_side && u.px.x == p.px.right() {
                    Some((i, p.mm.right(), along_y))
                } else if stacked && u.px.bottom() == p.px.y {
                    Some((i, along_x, p.mm.y - u.mm.h))
                } else if stacked && u.px.y == p.px.bottom() {
                    Some((i, along_x, p.mm.bottom()))
                } else {
                    None
                }
            })
        });
        let (i, x, y) = touching.unwrap_or_else(|| {
            let i = (0..mons.len()).find(|i| !placed.contains(i)).unwrap();
            (i, bounds(placed.iter().map(|&j| mons[j].mm)).right(), 0.0)
        });
        (mons[i].mm.x, mons[i].mm.y) = (x, y);
        placed.push(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(px: (i32, i32, i32, i32), mm: (f64, f64, f64, f64)) -> Zone {
        Zone {
            px: Px { x: px.0, y: px.1, w: px.2, h: px.3 },
            mm: Rect { x: mm.0, y: mm.1, w: mm.2, h: mm.3 },
        }
    }

    /// A desk as Little Big Mouse saved it: portrait ZOWIE, HP above, laptop.
    fn desk() -> [Zone; 3] {
        [
            zone((-1080, -320, 1080, 1920), (-434.07, -404.67, 299.0, 531.0)),
            zone((307, -1080, 1920, 1080), (-95.07, -336.0, 527.0, 296.0)),
            zone((0, 0, 2560, 1600), (0.0, 0.0, 344.0, 215.0)),
        ]
    }

    #[test]
    fn moves_inside_a_monitor_are_left_alone() {
        assert_eq!(cross(&desk(), (100, 100), (200, 300)), None);
        assert_eq!(cross(&desk(), (9999, 9999), (200, 300)), None);
    }

    #[test]
    fn crossing_keeps_the_physical_height() {
        let d = desk();
        // Laptop, 100 mm down its left edge, going left: 504.67 mm down the ZOWIE.
        let y = (100.0 * 1600.0 / 215.0) as i32;
        let (x2, y2) = cross(&d, (2, y), (-10, y)).unwrap();
        assert_eq!(x2, -1);
        assert!((y2 - (-320 + (504.67 * 1920.0 / 531.0) as i32)).abs() <= 3, "{y2}");
        // And straight back to where it came from.
        let back = cross(&d, (x2, y2), (x2 + 10, y2)).unwrap();
        assert_eq!(back.0, 0);
        assert!((back.1 - y).abs() <= 5, "{back:?}");
    }

    #[test]
    fn jumps_the_gap_above_the_laptop() {
        let d = desk();
        let (x, y) = cross(&d, (1280, 1), (1280, -20)).unwrap();
        assert_eq!(y, -1);
        // 172 mm along the laptop is 267 mm along the HP.
        assert!((x - (307 + (267.1 * 1920.0 / 527.0) as i32)).abs() <= 3, "{x}");
    }

    #[test]
    fn stops_where_nothing_is_there() {
        let d = desk();
        assert_eq!(cross(&d, (2555, 800), (2600, 810)), Some((2559, 810)));
        assert_eq!(cross(&d, (-1080, 800), (-1100, 800)), Some((-1080, 800)));
        assert_eq!(cross(&d, (1000, -1080), (1000, -1100)), Some((1000, -1080)));
        assert_eq!(cross(&d, (1000, 1599), (1000, 1620)), Some((1000, 1599)));
    }

    #[test]
    fn jumps_even_when_nothing_is_straight_across() {
        let d = desk();
        let zowie = |mm: f64| -320 + ((mm + 404.67) * 1920.0 / 531.0) as i32;
        let right = |mm| cross(&d, (-1, zowie(mm)), (20, zowie(mm)));
        // Above the HP, then the two halves of the 40 mm band between HP and laptop.
        assert_eq!(right(-380.0), Some((307, -1080)));
        assert_eq!(right(-30.0), Some((307, -1)));
        assert_eq!(right(-10.0), Some((0, 0)));
        // Every height of the ZOWIE's right edge leads somewhere, and so does all of the laptop's left edge.
        for y in -320..1600 {
            assert!(cross(&d, (-1, y), (20, y)).unwrap().0 >= 0, "{y}");
        }
        for y in 0..1600 {
            assert_eq!(cross(&d, (0, y), (-20, y)).unwrap().0, -1, "{y}");
        }
        // The HP sticks out past the laptop on both sides.
        assert_eq!(cross(&d, (310, -1), (310, 20)), Some((0, 0)));
        assert_eq!(cross(&d, (2220, -1), (2220, 20)), Some((2559, 0)));
    }

    #[test]
    fn corner_move_tries_both_edges() {
        // From the laptop's top right corner, nothing is right of it but the HP is above.
        assert_eq!(cross(&desk(), (2559, 0), (2565, -3)).unwrap().1, -1);
    }

    #[test]
    fn every_crossing_lands_on_a_monitor() {
        let d = desk();
        let mut seed = 1u32;
        let mut rnd = |n: i32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as i32 % n
        };
        for _ in 0..200_000 {
            let z = d[rnd(3) as usize].px;
            let from = (z.x + rnd(z.w), z.y + rnd(z.h));
            let to = (from.0 + rnd(6000) - 3000, from.1 + rnd(6000) - 3000);
            let end = cross(&d, from, to).unwrap_or(to);
            assert!(d.iter().any(|z| z.px.contains(end)), "{from:?} {to:?} {end:?}");
        }
    }

    #[test]
    fn first_guess_keeps_windows_arrangement() {
        let mon = |px: (i32, i32, i32, i32), w, h, primary| Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px { x: px.0, y: px.1, w: px.2, h: px.3 },
            mm: Rect { x: 0.0, y: 0.0, w, h },
            primary,
            scale: 1.0,
            angle: Angle::default(),
        };
        let mut m = [
            mon((-1080, 0, 1080, 1920), 299.0, 531.0, false),
            mon((0, 0, 2560, 1600), 344.0, 215.0, true),
            mon((0, -1080, 1920, 1080), 527.0, 296.0, false),
        ];
        arrange(&mut m);
        assert_eq!((m[0].mm.x, m[0].mm.y), (-299.0, 0.0));
        assert_eq!((m[1].mm.x, m[1].mm.y), (0.0, 0.0));
        assert_eq!((m[2].mm.x, m[2].mm.y), (0.0, -296.0));
    }

    #[test]
    fn picture_scale_is_the_same_on_every_monitor() {
        let d = desk();
        let canvas = bounds(d.iter().map(|z| z.mm));
        let pic = (3840.0, 2160.0);
        for f in [Framing::default(), Framing { zoom: 1.7, pan_x: -1.0, pan_y: 1.0 }] {
            let crops: Vec<_> = d.iter().map(|z| (z.mm, crop(canvas, z.mm, pic, f))).collect();
            let scale = crops[0].0.w / (crops[0].1.w * pic.0);
            for (mm, c) in &crops {
                assert!((mm.w / (c.w * pic.0) - scale).abs() < 1e-9);
                assert!((mm.h / (c.h * pic.1) - scale).abs() < 1e-9);
                assert!(c.x >= -1e-9 && c.y >= -1e-9 && c.right() <= 1.0 + 1e-9 && c.bottom() <= 1.0 + 1e-9);
            }
            // The gap between screens hides exactly that much picture.
            let hidden = (crops[2].1.y - crops[1].1.bottom()) * pic.1 * scale;
            assert!((hidden - 40.0).abs() < 1e-6, "{hidden}");
        }
    }

    #[test]
    fn angled_screens_show_what_is_really_behind_them() {
        let close = |a: [f64; 2], b: [f64; 2]| {
            assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{a:?} {b:?}")
        };
        let place = Rect { x: 100.0, y: 50.0, w: 400.0, h: 200.0 };
        let ahead = [300.0, 150.0, 600.0];
        let see = |angle, p| through(&glass(place, angle, ahead), p);
        let flat = Angle::default();
        close(see(flat, [0.2, 0.9]), [0.2, 0.9]);
        // Turned 30 degrees: the right edge is 200 cos 30 across and 200 sin 30 = 100 nearer.
        let across = 200.0 * 30f64.to_radians().cos();
        let turned = Angle { turn: 30.0, ..flat };
        close(see(turned, [1.0, 0.5]), [0.5 + across * 600.0 / 500.0 / 400.0, 0.5]);
        close(see(turned, [0.0, 0.5]), [0.5 - across * 600.0 / 700.0 / 400.0, 0.5]);
        // Tilted back: the top is further away, so it covers less.
        let top = 100.0 * 30f64.to_radians().cos() * 600.0 / 650.0;
        close(see(Angle { tilt: 30.0, ..flat }, [0.5, 0.0]), [0.5, 0.5 - top / 200.0]);
        // Leaning clockwise: the middle of the right edge drops.
        close(see(Angle { lean: 90.0, ..flat }, [1.0, 0.5]), [0.5, 0.5 + 200.0 / 200.0]);

        let g = glass(place, Angle { turn: -25.0, tilt: 15.0, lean: 5.0 }, [-80.0, 300.0, 500.0]);
        let back = inverse(&g);
        close(through(&back, through(&g, [0.1, 0.8])), [0.1, 0.8]);
        assert!(back[2][0] * 0.5 + back[2][1] * 0.5 + back[2][2] > 0.0);
    }

    #[test]
    fn the_canvas_holds_everything_angled_screens_show() {
        let mon = |x, w, turn| Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px::default(),
            mm: Rect { x, y: 0.0, w, h: 300.0 },
            primary: false,
            scale: 1.0,
            angle: Angle { turn, ..Default::default() },
        };
        let flat = [mon(0.0, 500.0, 0.0), mon(500.0, 500.0, 0.0)];
        assert_eq!(canvas(&flat), Rect { x: 0.0, y: 0.0, w: 1000.0, h: 300.0 });
        let mons = [mon(0.0, 500.0, -40.0), mon(500.0, 500.0, 20.0)];
        let all = canvas(&mons);
        let eye = [all.x + all.w / 2.0, all.y + all.h / 2.0, DISTANCE];
        for m in &mons {
            let g = glass(m.mm, m.angle, eye);
            for p in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                let [x, y] = through(&g, p);
                let (x, y) = (m.mm.x + x * m.mm.w, m.mm.y + y * m.mm.h);
                assert!(x > all.x - 0.5 && x < all.right() + 0.5 && y > all.y - 0.5 && y < all.bottom() + 0.5);
            }
        }
    }
}
