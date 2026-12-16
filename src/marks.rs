//! Draws where actions landed onto the screenshot the model chose them from,
//! so a run directory shows at a glance what was clicked. Coordinates in the
//! logs are on the model's 1000×1000 grid, which is hard to find by eye on a
//! 3840 px screenshot.

use crate::action::{Action, GridPoint};
use image::{Rgb, RgbImage};

const RING: Rgb<u8> = Rgb([255, 0, 64]);
const HALO: Rgb<u8> = Rgb([255, 255, 255]);

/// Digits 0-9 as 3×5 bitmaps, one row per entry, most significant bit left.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

fn to_pixel(point: GridPoint, shot: &RgbImage) -> (i64, i64) {
    let scale = |v: f64, extent: u32| (v.clamp(0.0, 1000.0) / 1000.0 * extent.saturating_sub(1) as f64).round() as i64;
    (scale(point.0, shot.width()), scale(point.1, shot.height()))
}

fn put(shot: &mut RgbImage, x: i64, y: i64, colour: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < shot.width() && (y as u32) < shot.height() {
        shot.put_pixel(x as u32, y as u32, colour);
    }
}

fn ring(shot: &mut RgbImage, (cx, cy): (i64, i64), radius: i64, width: i64, colour: Rgb<u8>) {
    let (inner, outer) = ((radius - width).max(0).pow(2), radius.pow(2));
    for y in -radius..=radius {
        for x in -radius..=radius {
            let d = x * x + y * y;
            if d <= outer && d >= inner {
                put(shot, cx + x, cy + y, colour);
            }
        }
    }
}

fn dot(shot: &mut RgbImage, (cx, cy): (i64, i64), radius: i64, colour: Rgb<u8>) {
    ring(shot, (cx, cy), radius, radius + 1, colour);
}

fn line(shot: &mut RgbImage, from: (i64, i64), to: (i64, i64), width: i64) {
    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
    for i in 0..=steps {
        let x = from.0 + (to.0 - from.0) * i / steps;
        let y = from.1 + (to.1 - from.1) * i / steps;
        dot(shot, (x, y), width, RING);
    }
}

fn label(shot: &mut RgbImage, number: usize, (x0, y0): (i64, i64), cell: i64) {
    let text = number.to_string();
    let width = text.len() as i64 * 4 * cell + cell;
    for y in 0..7 * cell {
        for x in 0..width {
            put(shot, x0 + x, y0 + y, HALO);
        }
    }
    for (i, digit) in text.bytes().enumerate() {
        let rows = DIGITS[(digit - b'0') as usize];
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) != 0 {
                    for dy in 0..cell {
                        for dx in 0..cell {
                            put(shot, x0 + cell + (i as i64 * 4 + col) * cell + dx, y0 + cell + row as i64 * cell + dy, RING);
                        }
                    }
                }
            }
        }
    }
}

/// A copy of `shot` with each pointer action numbered in order; `None` when
/// no action had a position.
pub fn mark_actions(shot: &RgbImage, actions: &[Action]) -> Option<RgbImage> {
    let radius = (shot.width().max(shot.height()) as i64 / 120).max(8);
    let width = (radius / 5).max(2);
    let cell = (radius / 4).max(2);
    let mut marked = shot.clone();
    let mut any = false;
    for (i, action) in actions.iter().enumerate() {
        let (at, to) = match action {
            Action::Click { at, .. } | Action::MouseMove { at } => (*at, None),
            Action::Drag { from, to } => (*from, Some(*to)),
            Action::Scroll { at: Some(at), .. } => (*at, None),
            _ => continue,
        };
        any = true;
        let centre = to_pixel(at, shot);
        if let Some(to) = to {
            let end = to_pixel(to, shot);
            line(&mut marked, centre, end, width / 2 + 1);
            ring(&mut marked, end, radius / 2, width, RING);
        }
        ring(&mut marked, centre, radius + width, width, HALO);
        ring(&mut marked, centre, radius, width, RING);
        dot(&mut marked, centre, width, RING);
        label(&mut marked, i + 1, (centre.0 + radius, centre.1 - radius - 7 * cell), cell);
    }
    any.then_some(marked)
}

/// The rectangle (x, y, width, height) around `at` that a close-up shows: a
/// quarter of the screen each way, kept inside it.
pub fn closeup_region(shot: &RgbImage, at: GridPoint) -> (u32, u32, u32, u32) {
    let (w, h) = shot.dimensions();
    let (cw, ch) = ((w / 4).max(1), (h / 4).max(1));
    let (cx, cy) = to_pixel(at, shot);
    let x0 = (cx - cw as i64 / 2).clamp(0, (w - cw) as i64);
    let y0 = (cy - ch as i64 / 2).clamp(0, (h - ch) as i64);
    (x0 as u32, y0 as u32, cw, ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Button;

    #[test]
    fn marks_clicks_and_skips_keys() {
        let shot = RgbImage::from_pixel(1001, 1001, Rgb([0, 0, 0]));
        let click = Action::Click { at: (500.0, 500.0), button: Button::Left, count: 1, modifiers: vec![] };
        let marked = mark_actions(&shot, &[Action::Key { keys: vec!["Return".into()] }, click]).unwrap();
        assert_eq!(*marked.get_pixel(500, 500), RING, "centre dot");
        assert_eq!(*marked.get_pixel(0, 0), Rgb([0, 0, 0]), "elsewhere untouched");
        assert!(mark_actions(&shot, &[Action::Type { text: "hi".into() }]).is_none());
    }
}
