//! Hides the agent's own console from its screenshots. The terminal running
//! `cua` prints the model's thoughts ("the display shows 391"), and a model
//! checking its work would read its own claims back off the screen.
//!
//! The console's visible area is painted flat grey rather than cut out of the
//! capture: it still covers whatever is behind it, so a click there lands in
//! the terminal, and the model should see that something is in the way.

use image::{Rgb, RgbImage};

/// The colour of the hidden area; the system prompt describes it.
pub const MASK: Rgb<u8> = Rgb([128, 128, 128]);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
    fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// The parts of `self` that `other` does not cover: up to four strips.
    fn minus(&self, other: &Rect) -> Vec<Rect> {
        let (left, top) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        if left >= right || top >= bottom {
            return vec![*self];
        }
        [
            Rect { x: self.x, y: self.y, w: self.w, h: top - self.y },
            Rect { x: self.x, y: bottom, w: self.w, h: self.bottom() - bottom },
            Rect { x: self.x, y: top, w: left - self.x, h: bottom - top },
            Rect { x: right, y: top, w: self.right() - right, h: bottom - top },
        ]
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect()
    }
}

/// An on-screen window, in the window server's front-to-back order.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub pid: i64,
    /// 0 for ordinary windows; floating panels sit a little higher. The Dock
    /// (20) and the menu bar are full-width, mostly transparent layers that
    /// hide nothing, so they never count as covering the console.
    pub layer: i64,
    pub alpha: f64,
    pub bounds: Rect,
}

const HIGHEST_COVERING_LAYER: i64 = 19;

/// The visible parts of windows owned by `own` processes: each such window
/// minus every ordinary window in front of it.
pub fn own_visible_areas(windows: &[Window], own: &[i64]) -> Vec<Rect> {
    let mut areas = Vec::new();
    for (i, window) in windows.iter().enumerate() {
        if window.layer != 0 || !own.contains(&window.pid) {
            continue;
        }
        let mut visible = vec![window.bounds];
        for front in &windows[..i] {
            let covers = !own.contains(&front.pid) && front.alpha > 0.0 && (0..=HIGHEST_COVERING_LAYER).contains(&front.layer);
            if covers {
                visible = visible.iter().flat_map(|r| r.minus(&front.bounds)).collect();
            }
        }
        areas.extend(visible);
    }
    areas
}

/// Paints `areas` (in screen points) onto a screenshot `scale` pixels per point.
pub fn paint(shot: &mut RgbImage, areas: &[Rect], scale: f64) {
    let (w, h) = (shot.width() as f64, shot.height() as f64);
    for area in areas {
        let x0 = (area.x * scale).floor().clamp(0.0, w) as u32;
        let y0 = (area.y * scale).floor().clamp(0.0, h) as u32;
        let x1 = (area.right() * scale).ceil().clamp(0.0, w) as u32;
        let y1 = (area.bottom() * scale).ceil().clamp(0.0, h) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                shot.put_pixel(x, y, MASK);
            }
        }
    }
}

/// `pid` and its ancestors, given `(pid, parent)` pairs for every process.
pub fn ancestry(pid: i64, parents: &[(i64, i64)]) -> Vec<i64> {
    let mut chain = vec![pid];
    let mut current = pid;
    while let Some(&(_, parent)) = parents.iter().find(|(p, _)| *p == current) {
        if parent <= 1 || chain.contains(&parent) {
            break;
        }
        chain.push(parent);
        current = parent;
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    fn win(pid: i64, layer: i64, bounds: Rect) -> Window {
        Window { pid, layer, alpha: 1.0, bounds }
    }
    fn area(rects: &[Rect]) -> f64 {
        rects.iter().map(|r| r.w * r.h).sum()
    }

    #[test]
    fn an_uncovered_console_is_hidden_whole() {
        let windows = [win(7, 0, rect(10.0, 10.0, 100.0, 50.0))];
        assert_eq!(own_visible_areas(&windows, &[7]), vec![rect(10.0, 10.0, 100.0, 50.0)]);
    }

    #[test]
    fn windows_in_front_stay_visible() {
        // A window over the console's right half; one behind it does not matter.
        let windows = [
            win(9, 0, rect(60.0, 0.0, 100.0, 100.0)),
            win(7, 0, rect(10.0, 10.0, 100.0, 50.0)),
            win(8, 0, rect(0.0, 0.0, 500.0, 500.0)),
        ];
        let visible = own_visible_areas(&windows, &[7]);
        assert_eq!(area(&visible), 50.0 * 50.0);
        assert!(visible.iter().all(|r| r.right() <= 60.0));
    }

    #[test]
    fn the_dock_and_menu_bar_hide_nothing() {
        let windows = [
            win(1, 24, rect(0.0, 0.0, 1920.0, 30.0)),
            win(2, 20, rect(0.0, 0.0, 1920.0, 1080.0)),
            win(7, 0, rect(10.0, 40.0, 100.0, 50.0)),
        ];
        assert_eq!(area(&own_visible_areas(&windows, &[7])), 100.0 * 50.0);
    }

    #[test]
    fn a_floating_panel_in_front_counts() {
        let windows = [win(3, 3, rect(0.0, 0.0, 50.0, 1000.0)), win(7, 0, rect(0.0, 0.0, 100.0, 100.0))];
        assert_eq!(area(&own_visible_areas(&windows, &[7])), 50.0 * 100.0);
    }

    #[test]
    fn painting_scales_points_to_pixels() {
        let mut shot = RgbImage::from_pixel(40, 40, Rgb([255, 255, 255]));
        paint(&mut shot, &[rect(5.0, 5.0, 5.0, 5.0), rect(15.0, 15.0, 100.0, 100.0)], 2.0);
        assert_eq!(*shot.get_pixel(10, 10), MASK);
        assert_eq!(*shot.get_pixel(19, 19), MASK);
        assert_eq!(*shot.get_pixel(20, 20), Rgb([255, 255, 255]));
        assert_eq!(*shot.get_pixel(39, 39), MASK, "clipped to the image, not dropped");
    }

    #[test]
    fn ancestry_walks_up_to_launchd() {
        let parents = [(50, 40), (40, 30), (30, 1), (99, 50)];
        assert_eq!(ancestry(50, &parents), vec![50, 40, 30]);
        assert_eq!(ancestry(5, &parents), vec![5]);
    }
}
