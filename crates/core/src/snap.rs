//! Lines up what is dragged with what is around it.

use crate::{Rect, place::{EDGE, GAP}};

/// Where things can line up, across and down: which part of the dragged thing (0 its start, 0.5 its middle, 1 its
/// end), and the place it goes to.
pub type Lines = [Vec<(f64, f64)>; 2];

/// What is being dragged: where it was at first, and where it would be now without snapping.
pub struct Held {
    from: Rect,
    free: Rect,
}

impl Held {
    pub fn new(at: Rect) -> Self {
        Self { from: at, free: at }
    }

    pub fn drag(&mut self, x: f64, y: f64) -> Rect {
        self.free.x += x;
        self.free.y += y;
        self.free
    }

    /// `at` moved to the nearest lines less than `near` away, and the lines it is on then. The place it was dragged
    /// from holds it too, so moving it down doesn't close a small gap beside it.
    pub fn snap(&self, mut at: Rect, lines: &Lines, near: f64) -> (Rect, [Option<f64>; 2]) {
        let axis = |pos: &mut f64, size: f64, from: f64, lines: &[(f64, f64)]| {
            let loose = *pos;
            let starts = lines.iter().map(|(part, to)| to - part * size);
            let best = starts.chain([from]).min_by(|a, b| (a - loose).abs().total_cmp(&(b - loose).abs()))?;
            if (best - loose).abs() >= near {
                return None;
            }
            *pos = best;
            lines.iter().find(|(part, to)| (to - part * size - best).abs() < 0.01).map(|l| l.1)
        };
        let on = [axis(&mut at.x, at.w, self.from.x, &lines[0]), axis(&mut at.y, at.h, self.from.y, &lines[1])];
        (at, on)
    }
}

/// Edges with the same edges of `o`, and middle with middle.
pub fn along(lines: &mut Lines, o: &Rect) {
    lines[0].extend([(0.0, o.x), (0.5, o.x + o.w / 2.0), (1.0, o.right())]);
    lines[1].extend([(0.0, o.y), (0.5, o.y + o.h / 2.0), (1.0, o.bottom())]);
}

/// Next to `o`, on any side, with `gap` between.
pub fn beside(lines: &mut Lines, o: &Rect, gap: f64) {
    lines[0].extend([(0.0, o.right() + gap), (1.0, o.x - gap)]);
    lines[1].extend([(0.0, o.bottom() + gap), (1.0, o.y - gap)]);
}

/// For a widget among `others` on a screen with this scaling: edges and middles, and the usual space between.
pub fn on_screen(all: &Rect, others: impl Iterator<Item = Rect>, scale: f32) -> Lines {
    let [edge, gap] = [EDGE, GAP].map(|d| (d * scale) as f64);
    let ends = [(all.x, all.right()), (all.y, all.bottom())];
    let mut lines: Lines = ends.map(|(start, end)| vec![(0.0, start + edge), (1.0, end - edge)]);
    along(&mut lines, all);
    for o in others {
        along(&mut lines, &o);
        beside(&mut lines, &o, gap);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn snaps_to_near_lines_only() {
        let laptop = rect(0.0, 0.0, 344.0, 215.0);
        let mut lines = Lines::default();
        along(&mut lines, &laptop);
        beside(&mut lines, &laptop, 0.0);
        let mut held = Held::new(rect(900.0, 900.0, 527.0, 296.0));
        let at = held.drag(-553.0, -860.0); // 347, 40: middles line up at -40.5
        assert_eq!(held.snap(at, &lines, 6.0), (rect(344.0, 40.0, 527.0, 296.0), [Some(344.0), None]));
        let at = held.drag(-436.0, -335.0); // -89, -295
        let (at, on) = held.snap(at, &lines, 6.0);
        assert_eq!((at.x, at.y, on), (-91.5, -296.0, [Some(172.0), Some(0.0)]));
    }

    #[test]
    fn a_gap_stays_unless_it_is_closed_on_purpose() {
        let mut lines = Lines::default();
        beside(&mut lines, &rect(0.0, 0.0, 300.0, 200.0), 0.0);
        let mut held = Held::new(rect(310.0, 0.0, 300.0, 200.0));
        let at = held.drag(-2.0, 70.0);
        assert_eq!(held.snap(at, &lines, 15.0).0, rect(310.0, 70.0, 300.0, 200.0));
        let at = held.drag(-5.0, 0.0);
        assert_eq!(held.snap(at, &lines, 15.0).0, rect(300.0, 70.0, 300.0, 200.0));
    }
}
