//! RGB24 reference frames, top-to-bottom, in displayed orientation.
use crate::Hit;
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
fn change(a: &[u8], b: &[u8]) -> f64 {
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
    let cutoff = (median * 4).clamp(24, 48);
    hist[cutoff + 1..].iter().sum::<usize>() as f64 / a.len() as f64
}

/// Samples on a 10 Hz presentation timeline, 200 ms apart.
pub fn samples(time: f64) -> [usize; 3] {
    let first = ((time - 0.2).max(0.) * 10.).round() as usize;
    [first, first + 2, first + 4]
}
pub fn apply(hit: &mut Hit, frames: &[Vec<u8>]) {
    if frames.len() < 2 {
        return;
    }
    let amount = frames
        .windows(2)
        .map(|w| change(&w[0], &w[1]))
        .fold(0., f64::max);
    hit.score += if (0.003..=0.2).contains(&amount) {
        1.
    } else {
        -2.
    };
}
