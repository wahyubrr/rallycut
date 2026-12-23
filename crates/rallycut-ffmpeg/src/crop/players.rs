//! Separate the two ends of a fixed, baseline-facing court. In the
//! perspective view the far player occupies very few pixels, so counting
//! moving pixels across the whole court almost always favors the near one.
use super::{Camera, HZ};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Players {
    pub(super) far: Option<f64>,
    pub(super) stroke: Option<f64>,
    pub(super) receiver_tracked: bool,
    far_motion: usize,
    near_motion: usize,
}

impl Camera {
    // Look for the thin, bright net band across the middle of the court.
    // Allow a small slope. Ignore short features such as shirts and lights.
    pub(super) fn net_row(&self, frame: &[u8]) -> Option<usize> {
        let (w, h) = (self.sample_width, self.sample_height);
        if w < 96 || h < 96 {
            return None;
        }
        let distance = (w / 135).max(3);
        let mut best = 0;
        let mut row = None;
        for y in h / 4..h * 7 / 10 {
            if !self.court.contains_normalized(0.5, y as f32 / h as f32) {
                continue;
            }
            for slope in -3..=3isize {
                let mut score = 0;
                for x in (w / 4..w * 3 / 4).step_by(3) {
                    let r = y.saturating_add_signed((x as isize - w as isize / 2) * slope / 100);
                    if r < distance || r + distance >= h {
                        continue;
                    }
                    let green = |row: usize| frame[4 * (row * w + x) + 1];
                    let contrast =
                        green(r).saturating_sub(green(r - distance).max(green(r + distance)));
                    score += usize::from(contrast.min(60));
                }
                if score > best && score > w / 6 * 12 {
                    row = Some(y);
                    best = score;
                }
            }
        }
        row
    }

    pub(super) fn players(&self, net: usize, frame: &[u8], prev: &[u8]) -> Players {
        let (w, h) = (self.sample_width, self.sample_height);
        // Estimate apparent player size from the shorter side. Exclude
        // near-player columns that cross the net in the image.
        let scale = w.min(h);
        let mut high = [0usize; 96];
        let mut low = [0usize; 96];
        let mut near = [0usize; 96];
        let split = net.saturating_sub(scale / 60);
        let feet = net + scale / 45;
        for y in net.saturating_sub(scale / 10)..(net + scale / 2).min(h) {
            for x in 0..w {
                let k = (y * w + x) * 4 + 1;
                if frame[k].abs_diff(prev[k]) < 17
                    || !self
                        .court
                        .contains_normalized(x as f32 / w as f32, y as f32 / h as f32)
                {
                    continue;
                }
                let bin = x * 96 / w;
                if y < split {
                    high[bin] += 1;
                } else if y < feet {
                    low[bin] += 1;
                } else {
                    near[bin] += 1;
                }
            }
        }
        let mut result = Players {
            near_motion: near.iter().sum(),
            ..Players::default()
        };
        if result.near_motion > w * scale / 15 {
            return Players::default();
        }
        for mid in 10..86 {
            if near[mid - 8..=mid + 8].iter().sum::<usize>() > scale / 20 {
                continue;
            }
            let range = mid - 3..=mid + 3;
            let upper: usize = high[range.clone()].iter().sum();
            let lower: usize = low[range.clone()].iter().sum();
            let mass = upper + lower;
            if upper < 4 || lower < 3 || mass < 14 || mass <= result.far_motion {
                continue;
            }
            let center = range.map(|i| (high[i] + low[i]) * i).sum::<usize>() as f64 / mass as f64;
            result.far = Some((center + 0.5) / 96.);
            result.far_motion = mass;
        }
        result
    }

    // Anticipate the return by looking ahead a quarter second. Estimate
    // the side in play from sustained movement, normalized for perspective.
    pub(super) fn frame_exchange(&self, focus: &mut [f64], observations: &[Players]) {
        let span = self.width as f64 / self.source.0 as f64;
        let scale = self.sample_height.min(self.sample_width) as f64 / 540.;
        let mut last = None;
        for (i, target) in focus.iter_mut().enumerate() {
            let near = *target;
            // Start framing a likely hitter shortly before the swing. The
            // confirmed ball path still takes precedence after this pass.
            if let Some(x) = observations[i.saturating_sub(2)..(i + 5).min(observations.len())]
                .iter()
                .rev()
                .find_map(|p| p.stroke)
            {
                *target = x;
                continue;
            }
            let window = &observations[i.saturating_sub(5)..(i + 7).min(observations.len())];
            // Do not drift into empty space when the receiver pauses between
            // preparation and contact. Discard a stale sighting after a second.
            if let Some((far, power)) = receiver(window) {
                last = Some((i, far, power));
            }
            let Some((index, far, power)) = last.filter(|(j, _, _)| i - j <= HZ) else {
                *target = near * 0.45 + 0.55 * 0.5;
                continue;
            };
            // Large, quick movements below the net usually accompany the
            // near-side stroke. A stationary foreground player should not
            // pull the camera away from a distant return.
            let local = &observations[i.saturating_sub(2)..(i + 4).min(observations.len())];
            let near_power =
                local.iter().map(|o| o.near_motion).sum::<usize>() as f64 / local.len() as f64;
            let far_power = power * (1. - (i - index) as f64 / HZ as f64);
            let near_swing = ((near_power / scale.powi(2) - 1000.) / 1000.).clamp(0., 1.);
            let far_swing = (far_power / (45. * scale.powi(2))).min(1.);
            let tracking = window.iter().filter(|p| p.receiver_tracked).count() * 2 >= window.len();
            let receiver_weight = if tracking {
                0.8 + 0.15 * far_swing
            } else {
                0.55 + 0.4 * far_swing
            };
            let weight = receiver_weight * (1. - 0.9 * near_swing);
            let aim = near + (far - near) * weight;
            // Keep both players inside the frame with racquet room when
            // possible. Otherwise give the active side the clear view.
            let margin = span * 0.38;
            let left = near.max(far) - margin;
            let right = near.min(far) + margin;
            *target = if left <= right {
                aim.clamp(left, right)
            } else {
                aim
            };
        }
    }
}

// Require several observations in the same neighborhood. A ball or an
// isolated flash above the net must not acquire the camera by itself.
fn receiver(window: &[Players]) -> Option<(f64, f64)> {
    let mut xs = [0.; 12];
    let mut count = 0;
    for x in window.iter().filter_map(|p| p.far) {
        xs[count] = x;
        count += 1;
    }
    if count < 3 {
        return None;
    }
    xs[..count].sort_unstable_by(f64::total_cmp);
    let far = xs[count / 2];
    let mut support = 0;
    let mut activity = 0;
    for obs in window {
        if obs.far.is_some_and(|x| (x - far).abs() < 0.07) {
            support += 1;
            activity += obs.far_motion;
        }
    }
    (support >= 3).then_some((far, activity as f64 / window.len() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Court, Crop, Orientation};

    fn camera() -> Camera {
        Camera::new(
            1080,
            1920,
            Crop {
                court: Court::default(),
                orientation: Orientation::Portrait,
                zoom: 2.4,
                trail: false,
                player_ai: false,
                tracknet: false,
                vertical: Some(50),
            },
        )
        .unwrap()
    }

    #[test]
    fn separate_distant_player_from_foreground_crossing_net() {
        let camera = camera();
        let (w, h) = (camera.sample_width, camera.sample_height);
        let mut bg = vec![0; 4 * w * h];
        assert_eq!(camera.net_row(&bg), None);
        for x in w / 4..3 * w / 4 {
            bg[(500 * w + x) * 4 + 1] = 255;
        }
        assert_eq!(camera.net_row(&bg), Some(500));
        let mut image = bg.clone();
        for y in 470..590 {
            for x in 380..406 {
                image[(y * w + x) * 4 + 1] = 100;
            }
        }
        assert!(camera.players(500, &image, &bg).far.is_none());
        for y in 482..505 {
            for x in 180..185 {
                image[(y * w + x) * 4 + 1] = 100;
            }
        }
        let obs = camera.players(500, &image, &bg);
        assert!((obs.far.unwrap() - 0.34).abs() < 0.02);
        assert!(obs.near_motion > obs.far_motion);
    }

    #[test]
    fn lead_return_hold_briefly_then_follow_near_stroke() {
        let camera = camera();
        let mut obs = [Players::default(); 60];
        let mut focus = [0.9; 60];
        let returning = Players {
            stroke: None,
            receiver_tracked: false,
            far: Some(0.34),
            far_motion: 80,
            near_motion: 500,
        };
        obs[1] = returning;
        obs[12..23].fill(returning);
        for o in &mut obs[30..38] {
            o.near_motion = 3000;
        }
        camera.frame_exchange(&mut focus, &obs);
        assert!((focus[1] - 0.68).abs() < 0.001);
        assert!(focus[11] < 0.5);
        assert!(focus[23] < 0.5);
        assert!(focus[33] > 0.8);
        assert!((focus[59] - 0.68).abs() < 0.001);
    }

    #[test]
    fn keep_both_in_view_if_the_crop_can_fit_them() {
        let camera = camera();
        let obs = [Players {
            stroke: None,
            receiver_tracked: false,
            far: Some(0.42),
            far_motion: 80,
            near_motion: 100,
        }; 20];
        let mut focus = [0.7; 20];
        camera.frame_exchange(&mut focus, &obs);
        assert!(focus.iter().all(|x| (0.54..0.58).contains(x)));
    }
}
