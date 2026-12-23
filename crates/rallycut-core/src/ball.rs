//! Short tracks of compact yellow-green objects in display-oriented BGRA video.
use crate::motion::Court;
use std::collections::VecDeque;
pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;
pub const HZ: usize = 20;
type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub end: f64,
    pub path: [Point; 4],
}
impl Flight {
    pub fn near(&self, time: f64, center: Point, scale: f32) -> bool {
        self.path.iter().enumerate().any(|(i, p)| {
            let t = self.end - (3 - i) as f64 / HZ as f64;
            (time - t).abs() <= 0.115 && (p[0] - center[0]).hypot(p[1] - center[1]) < 2.8 * scale
        })
    }
    pub fn direction(&self) -> &'static str {
        let dx = self.path[3][0] - self.path[0][0];
        let dy = self.path[3][1] - self.path[0][1];
        if dx.abs() > dy.abs() {
            if dx > 0. {
                "right"
            } else {
                "left"
            }
        } else if dy > 0. {
            "down"
        } else {
            "up"
        }
    }
}

fn yellow(p: &[u8]) -> bool {
    let (b, g, r) = (p[0] as i16, p[1] as i16, p[2] as i16);
    g >= 135 && r >= 100 && g - b >= 42 && r - b >= 22 && r - g <= 38 && g - r <= 95
}

// Use the top-left of a small colour patch as a seed. Reject adjacent
// colour outside the patch (clothing, wall graphics) and stationary seeds.
fn candidates(frame: &[u8], prev: &[u8], court: Court, width: usize, height: usize) -> Vec<Point> {
    let mut found = vec![];
    let at = |x: usize, y: usize| yellow(&frame[(y * width + x) * 4..]);
    for (i, p) in frame.chunks_exact(4).enumerate() {
        if !yellow(p) {
            continue;
        }
        let (x, y) = (i % width, i / width);
        if x < 9
            || y < 9
            || x + 10 >= width
            || y + 10 >= height
            || !court.contains_normalized(x as f32 / width as f32, y as f32 / height as f32)
            || at(x - 1, y)
            || at(x, y - 1)
            || (!prev.is_empty() && yellow(&prev[i * 4..]))
        {
            continue;
        }
        if !(at(x + 1, y) || at(x, y + 1)) {
            continue;
        }
        if (0..=16).any(|j| {
            at(x - 8 + j, y - 8)
                || at(x - 8 + j, y + 8)
                || at(x - 8, y - 8 + j)
                || at(x + 8, y - 8 + j)
        }) {
            continue;
        }
        let (mut sx, mut sy, mut count) = (0, 0, 0);
        for row in y - 7..=y + 7 {
            for col in x - 7..=x + 7 {
                if at(col, row) {
                    sx += col;
                    sy += row;
                    count += 1;
                }
            }
        }
        if !(3..=56).contains(&count) {
            continue;
        }
        let pt = [sx as f32 / count as f32, sy as f32 / count as f32];
        if !found.contains(&pt) {
            found.push(pt);
        }
        // A cluttered frame is ambiguous. Bound the matching cost.
        if found.len() > 16 {
            return vec![];
        }
    }
    found
}

fn consistent(a: Point, b: Point, c: Point) -> bool {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let speed = x.hypot(y);
    (5.0..=115.0).contains(&speed) && (c[0] - b[0] - x).hypot(c[1] - b[1] - y) <= 2. + 0.28 * speed
}

#[derive(Default)]
pub struct BallTracker {
    prev: Vec<u8>,
    frames: VecDeque<Vec<Point>>,
    pub recent: VecDeque<Flight>,
}
impl BallTracker {
    pub fn push(&mut self, time: f64, frame: &[u8], court: Court, width: usize, height: usize) {
        assert_eq!(frame.len(), width * height * 4);
        let points = candidates(frame, &self.prev, court, width, height);
        self.prev.clear();
        self.prev.extend_from_slice(frame);
        self.recent.retain(|f| time - f.end <= 0.46);
        self.frames.push_back(points);
        if self.frames.len() < 4 {
            return;
        }
        let first = self.frames.pop_front().unwrap();
        for a in first {
            'next: for &b in &self.frames[0] {
                for &c in &self.frames[1] {
                    if !consistent(a, b, c) {
                        continue;
                    }
                    for &d in &self.frames[2] {
                        if consistent(b, c, d) {
                            self.recent.push_back(Flight {
                                end: time,
                                path: [a, b, c, d],
                            });
                            break 'next;
                        }
                    }
                }
            }
        }
    }
}

/// Crop tracking can look one frame ahead. A passing ball must add
/// yellow contrast relative to the same pixels before AND after it passes.
/// This suppresses court texture flickering across the color threshold.
#[derive(Default)]
pub struct CropTracker {
    frames: VecDeque<Vec<Point>>,
    mask: Vec<u8>,
}

impl CropTracker {
    /// Compact moving patches from the middle frame. These can refine
    /// a known flight but are insufficient to establish one.
    pub fn observations(&self) -> &[Point] {
        self.frames.back().map_or(&[], Vec::as_slice)
    }

    pub fn track(
        &mut self,
        before: &[u8],
        current: &[u8],
        after: &[u8],
        court: Court,
        width: usize,
        height: usize,
    ) -> Option<[Point; 3]> {
        assert_eq!(current.len(), width * height * 4);
        assert_eq!(before.len(), current.len());
        assert_eq!(after.len(), current.len());
        self.mask.resize(current.len(), 0);
        self.mask.fill(0);
        for (i, p) in current.chunks_exact(4).enumerate() {
            if !yellow(p) {
                continue;
            }
            let k = i * 4;
            let distinct = |other: &[u8]| {
                let blue = p[0] as i16 - other[k] as i16;
                let green = p[1] as i16 - other[k + 1] as i16;
                let red = p[2] as i16 - other[k + 2] as i16;
                (green + red - 2 * blue >= 40 && green.max(red) >= 8)
                    || (green >= 35 && red >= 25 && green - blue >= 10)
            };
            if distinct(before) && distinct(after) {
                self.mask[k..k + 4].copy_from_slice(p);
            }
        }
        if self.frames.len() == 3 {
            self.frames.pop_front();
        }
        let mut points = candidates(&self.mask, &[], court, width, height);
        // A ball in flight moves independently. Reject patches embedded in
        // larger moving objects such as a yellow racquet or a player's kit.
        points.retain(|&[cx, cy]| {
            let (x, y) = (cx.round() as usize, cy.round() as usize);
            let (mut moving, mut total) = (0, 0);
            for row in y.saturating_sub(12)..=(y + 12).min(height - 1) {
                for col in x.saturating_sub(12)..=(x + 12).min(width - 1) {
                    let radius2 = row.abs_diff(y).pow(2) + col.abs_diff(x).pow(2);
                    if !(36..=144).contains(&radius2) {
                        continue;
                    }
                    let k = (row * width + col) * 4 + 1;
                    total += 1;
                    if current[k].abs_diff(before[k]) > 26 || current[k].abs_diff(after[k]) > 26 {
                        moving += 1;
                    }
                }
            }
            moving * 6 < total
        });
        self.frames.push_back(points);
        self.short_path()
    }

    /// A unique three-frame path can guide framing even when the stricter
    /// four-frame rally detector loses the ball to blur or an occlusion.
    fn short_path(&self) -> Option<[Point; 3]> {
        if self.frames.len() != 3 {
            return None;
        }
        let mut path = None;
        for &a in &self.frames[0] {
            for &b in &self.frames[1] {
                for &c in &self.frames[2] {
                    if consistent(a, b, c) {
                        if path.is_some() {
                            return None;
                        }
                        path = Some([a, b, c]);
                    }
                }
            }
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(xs: [usize; 4], y: usize) -> BallTracker {
        let mut tracker = BallTracker::default();
        let mut frame = vec![0; WIDTH * HEIGHT * 4];
        for (i, x) in xs.into_iter().enumerate() {
            frame.fill(0);
            for row in y..y + 3 {
                for col in x..x + 3 {
                    let k = (row * WIDTH + col) * 4;
                    frame[k..k + 4].copy_from_slice(&[45, 230, 195, 255]);
                }
            }
            tracker.push(
                i as f64 / HZ as f64,
                &frame,
                Court::default(),
                WIDTH,
                HEIGHT,
            );
        }
        tracker
    }
    #[test]
    fn moving_ball_requires_a_nearby_player_at_the_right_time() {
        let t = run([200, 220, 239, 257], 300);
        let f = t.recent.front().unwrap();
        assert_eq!(f.direction(), "right");
        assert!(f.near(0., [190., 300.], 25.));
        assert!(!f.near(0., [750., 300.], 25.));
        assert!(!f.near(1., [190., 300.], 25.));
    }
    #[test]
    fn reject_patch_on_a_larger_moving_object() {
        let background = [60, 60, 60, 255].repeat(320 * 180);
        let mut tracker = CropTracker::default();
        for x in [70, 100, 130] {
            let mut frame = background.clone();
            for y in 78..103 {
                for col in x - 12..=x + 12 {
                    let k = (y * 320 + col) * 4;
                    let color = if (90..93).contains(&y) && (x..x + 3).contains(&col) {
                        [45, 230, 195, 255]
                    } else {
                        [140, 140, 140, 255]
                    };
                    frame[k..k + 4].copy_from_slice(&color);
                }
            }
            assert!(tracker
                .track(&background, &frame, &background, Court::default(), 320, 180)
                .is_none());
        }
    }

    #[test]
    fn crop_rejects_flickering_court_and_tracks_a_passing_ball() {
        for (color, expected) in [([164, 210, 187, 255], false), ([45, 230, 195, 255], true)] {
            let background = [166, 210, 187, 255].repeat(320 * 180);
            let mut tracker = CropTracker::default();
            let mut path = None;
            for x in [70, 90, 110] {
                let mut frame = background.clone();
                for y in 90..93 {
                    for col in x..x + 3 {
                        let k = (y * 320 + col) * 4;
                        frame[k..k + 4].copy_from_slice(&color);
                    }
                }
                path = tracker.track(&background, &frame, &background, Court::default(), 320, 180);
            }
            assert_eq!(path.is_some(), expected);
        }
    }
    #[test]
    fn reject_stationary_erratic_and_off_court_objects() {
        assert!(run([200; 4], 300).recent.is_empty());
        assert!(run([200, 220, 240, 210], 300).recent.is_empty());
        assert!(run([200, 220, 240, 260], 60).recent.is_empty());
    }
}
