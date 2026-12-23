//! RGB24 reference frames, top-to-bottom, in displayed orientation.

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 180;
pub const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
#[derive(Clone, Copy)]
pub struct Court {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}
impl Default for Court {
    fn default() -> Self {
        Self {
            left: 12,
            top: 65,
            right: 308,
            bottom: 153,
        }
    }
}
impl Court {
    pub(crate) fn patch_width(self) -> usize {
        self.right - self.left
    }
    pub fn center_y(self) -> f64 {
        (self.top + self.bottom) as f64 / (2. * HEIGHT as f64)
    }

    pub fn contains_normalized(self, x: f32, y: f32) -> bool {
        let (x, y) = (x * WIDTH as f32, y * HEIGHT as f32);
        x >= self.left as f32
            && x < self.right as f32
            && y >= self.top as f32
            && y < self.bottom as f32
    }

    pub fn percent([x, y, w, h]: [f64; 4]) -> Result<Self, &'static str> {
        if !(x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 100. && y + h <= 100.) {
            return Err("Court must fit inside 0–100 percent");
        }
        let col = |v: f64| (v * WIDTH as f64 / 100.).round() as usize;
        let row = |v: f64| (v * HEIGHT as f64 / 100.).round() as usize;
        let rect = Self {
            left: col(x),
            top: row(y),
            right: col(x + w),
            bottom: row(y + h),
        };
        if rect.left == rect.right || rect.top == rect.bottom {
            return Err("Court covers fewer than one pixel");
        }
        Ok(rect)
    }
    /// Convert only the selected area. Integer BT.601 weights keep the same
    /// rounding on desktop and mobile.
    pub fn grayscale(&self, rgb: &[u8]) -> Result<Vec<u8>, &'static str> {
        if rgb.len() != FRAME_BYTES {
            return Err("Expected 320x180 RGB24");
        }
        let mut gray = Vec::with_capacity((self.right - self.left) * (self.bottom - self.top));
        for y in self.top..self.bottom {
            for p in rgb[3 * (y * WIDTH + self.left)..3 * (y * WIDTH + self.right)].chunks_exact(3)
            {
                gray.push(
                    ((4899 * p[0] as u32 + 9617 * p[1] as u32 + 1868 * p[2] as u32 + 8192) >> 14)
                        as u8,
                );
            }
        }
        Ok(gray)
    }
}
pub(crate) fn noise_floor(a: &[u8], b: &[u8]) -> u8 {
    let mut hist = [0usize; 256];
    for (&x, &y) in a.iter().zip(b) {
        hist[x.abs_diff(y) as usize] += 1
    }
    // Raise the noise floor on grainy footage. Cap it so large movements
    // still count toward the camera-shake rejection threshold.
    let mut count = 0;
    let median = hist
        .iter()
        .position(|n| {
            count += n;
            count > a.len() / 2
        })
        .unwrap_or(0);
    (median * 4).clamp(24, 48) as u8
}

pub const SAMPLE_COUNT: usize = 5;
pub fn samples(time: f64) -> [usize; SAMPLE_COUNT] {
    let first = ((time * 10.).round() as usize).saturating_sub(4);
    std::array::from_fn(|i| first + 2 * i)
}

impl Court {
    /// Look for repeated movement in the same local patch. A loud sound
    /// cannot override a static court or a whole-frame exposure change.
    pub fn evidence(&self, frames: &[Vec<u8>]) -> Option<f64> {
        const TILE: usize = 12;
        let width = self.right - self.left;
        let height = self.bottom - self.top;
        if frames.len() < 3 || frames.iter().any(|frame| frame.len() != width * height) {
            return None;
        }
        let cols = width.div_ceil(TILE);
        let rows = height.div_ceil(TILE);
        let mut previous = vec![0u16; (cols + 1) * (rows + 1)];
        let mut current = previous.clone();
        let mut best = 0;
        for (index, pair) in frames.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let cutoff = noise_floor(a, b);
            current.fill(0);
            let mut changed = 0;
            // Four overlapping 24x24 windows avoid losing a player at a tile boundary.
            for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
                if x.abs_diff(y) <= cutoff {
                    continue;
                }
                changed += 1;
                let cell = (i / width / TILE) * (cols + 1) + (i % width / TILE);
                for offset in [0, 1, cols + 1, cols + 2] {
                    current[cell + offset] += 1;
                }
            }
            if changed * 5 > width * height {
                previous.fill(0);
                continue;
            }
            // A single flash can change two adjacent pairs. Require the
            // outer frames to differ too (checked below).
            for (cell, (now, before)) in current.iter_mut().zip(&previous).enumerate() {
                // Reject scattered changes unless one window accounts for at least 1/8.
                if usize::from(*now) * 8 < changed {
                    *now = 0;
                }
                let strength = (*now).min(*before);
                if strength < 20 || strength <= best {
                    continue;
                }
                let left = (cell % (cols + 1) * TILE).saturating_sub(TILE);
                let top = (cell / (cols + 1) * TILE).saturating_sub(TILE);
                let mut persistent = 0;
                for row in top..((cell / (cols + 1) + 1) * TILE).min(height) {
                    for col in left..((cell % (cols + 1) + 1) * TILE).min(width) {
                        let i = row * width + col;
                        if frames[index - 1][i].abs_diff(b[i]) > cutoff {
                            persistent += 1;
                        }
                    }
                }
                if persistent >= 16 {
                    best = strength;
                }
            }
            std::mem::swap(&mut previous, &mut current);
        }
        match best {
            0..=19 => None,
            20..=49 => Some(1.),
            _ => Some(3.),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(x: usize, y: usize) -> Vec<u8> {
        let mut rgb = vec![0; FRAME_BYTES];
        for row in y..y + 16 {
            let start = (row * WIDTH + x) * 3;
            rgb[start..start + 24].fill(200);
        }
        Court::default().grayscale(&rgb).unwrap()
    }

    #[test]
    fn sustained_movement_must_be_inside_court() {
        let court = Court::default();
        let sequence = |y| [116, 120, 124, 128, 132].map(|x| scene(x, y));
        assert_eq!(court.evidence(&sequence(90)), Some(3.));
        assert_eq!(court.evidence(&sequence(10)), None);
        assert_eq!(court.evidence(&sequence(90)[..2]), None);
    }

    #[test]
    fn still_frames_and_transient_changes_are_rejected() {
        let court = Court::default();
        let still = scene(110, 90);
        let mut frames = vec![still.clone(); 5];
        assert_eq!(court.evidence(&frames), None);
        frames[2] = scene(116, 90);
        assert_eq!(court.evidence(&frames), None);
        frames[2].fill(255);
        frames[3].fill(100);
        assert_eq!(court.evidence(&frames), None);
    }
}
