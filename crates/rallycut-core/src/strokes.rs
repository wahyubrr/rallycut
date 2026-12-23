//! Court motion descriptors on the existing 10 Hz luminance stream.
use crate::{
    motion::{noise_floor, Court},
    Hit,
};

#[derive(Clone, Copy, Debug, Default)]
struct Patch {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    n: f32,
}
impl Patch {
    fn near(self, q: Self) -> bool {
        (self.x - q.x).abs() < self.w.max(self.h) * 1.4 + 6.
            && (self.y - q.y).abs() < self.h * 0.65 + 3.
    }
}
#[derive(Default)]
pub struct Tracker {
    previous: Vec<u8>,
    frames: Vec<Vec<Patch>>,
}
impl Tracker {
    pub fn push(&mut self, court: Court, gray: &[u8]) {
        let width = court.patch_width();
        if gray.is_empty() || gray.len() % width != 0 {
            self.frames.push(vec![]);
            self.previous.clear();
            return;
        }
        let mut patches = vec![];
        if !self.previous.is_empty() && self.previous.len() == gray.len() {
            let step = width.div_ceil(4) + 2;
            let mut tiles = vec![0usize; step * ((gray.len() / width).div_ceil(4) + 2)];
            let cutoff = noise_floor(&self.previous, gray);
            let mut total = 0;
            for (i, (a, b)) in self.previous.iter().zip(gray).enumerate() {
                if a.abs_diff(*b) > cutoff {
                    tiles[(i / width / 4 + 1) * step + i % width / 4 + 1] += 1;
                    total += 1;
                }
            }
            if total * 5 < gray.len() {
                let mut stack = vec![];
                for seed in step..tiles.len() - step {
                    if tiles[seed] < 2 {
                        continue;
                    }
                    let mut n = 0;
                    let (mut l, mut r, mut t, mut b) =
                        (seed % step, seed % step, seed / step, seed / step);
                    stack.push(seed);
                    while let Some(k) = stack.pop() {
                        if tiles[k] < 2 {
                            continue;
                        }
                        n += std::mem::take(&mut tiles[k]);
                        l = l.min(k % step);
                        r = r.max(k % step);
                        t = t.min(k / step);
                        b = b.max(k / step);
                        for row in [k - step, k, k + step] {
                            for j in row - 1..=row + 1 {
                                if tiles[j] >= 2 {
                                    stack.push(j);
                                }
                            }
                        }
                    }
                    if n >= 8 && r > l && b > t {
                        patches.push(Patch {
                            x: ((l + r) * 2) as f32,
                            y: ((t + b) * 2) as f32,
                            w: ((r - l + 1) * 4) as f32,
                            h: ((b - t + 1) * 4) as f32,
                            n: n as f32,
                        });
                    }
                }
            }
        }
        self.frames.push(patches);
        self.previous.clear();
        self.previous.extend_from_slice(gray);
    }
    // Compare the changing silhouette with nearby frames. A broad,
    // accelerating movement is stronger evidence than a steady translation.
    fn score(&self, i: usize, p: Patch) -> f32 {
        if p.w < 12. || p.n < 16. {
            return 0.;
        }
        let nearby = |k: usize| {
            self.frames[k]
                .iter()
                .copied()
                .filter(|&q| p.near(q))
                .max_by(|a, b| a.n.total_cmp(&b.n))
                .unwrap_or_default()
        };
        let mut base = 0.;
        let mut span = 0.;
        let mut count = 0.;
        let mut adjacent = 0f32;
        for k in i.saturating_sub(5)..(i + 6).min(self.frames.len()) {
            let q = nearby(k);
            if k.abs_diff(i) >= 3 {
                base += q.n;
                span += q.w;
                count += 1.;
            }
            if k.abs_diff(i) == 1 {
                adjacent = adjacent.max(q.n);
            }
        }
        if count == 0. || adjacent < p.n * 0.18 {
            return 0.;
        }
        let burst = (1. - base / count / p.n).clamp(0., 1.);
        let extension = (1. - span / count / p.w).clamp(0., 1.);
        let shape = (p.w / p.h.max(12.)).min(1.8);
        let response = self.response(i, p);
        // Reject small hand/foot movements when a larger player occupies
        // the same region. Use local scale rather than a fixed near-side size.
        let scale = self.frames[i.saturating_sub(8)..(i + 9).min(self.frames.len())]
            .iter()
            .flatten()
            .filter(|q| q.near(p) || p.near(**q))
            .map(|q| q.h)
            .fold(p.h, f32::max);
        if p.w < scale * if response { 0.70 } else { 1.02 } || p.n < scale * scale * 0.10 {
            return 0.;
        }
        0.45 * burst + 0.25 * extension + 0.22 * shape + if response { 0.1 } else { 0. }
    }

    fn response(&self, i: usize, p: Patch) -> bool {
        self.frames[(i + 1)..(i + 15).min(self.frames.len())]
            .iter()
            .filter(|frame| {
                frame.iter().any(|q| {
                    q.n >= 10. && (p.y - q.y).abs() > p.h.max(q.h) * 0.75 + 3. && q.w >= 8.
                })
            })
            .count()
            >= 2
    }

    // A single soft impact could be a distant return. Only discount runs of
    // similar, closely spaced impacts with motion confined to one player.
    pub(crate) fn reject_handling(&self, hits: &mut Vec<Hit>) {
        const STRONG_IMPACT: f64 = 16.;
        let mut rejected = vec![false; hits.len()];
        for (j, run) in hits.windows(3).enumerate() {
            let a = run[1].time - run[0].time;
            let b = run[2].time - run[1].time;
            // Scores include the motion bonus. A sharp impact anywhere in
            // the triplet breaks the pattern, even for a stationary player.
            if a.max(b) > 1.4
                || a.max(b) > 1.6 * a.min(b)
                || run.iter().any(|h| h.score >= STRONG_IMPACT)
            {
                continue;
            }
            let [Some(p), Some(q), Some(r)] =
                std::array::from_fn(|k| self.local_motion(run[k].time))
            else {
                continue;
            };
            let scale = p.h.max(q.h).max(r.h);
            if (p.x.max(q.x).max(r.x) - p.x.min(q.x).min(r.x)) <= scale * 1.25
                && (p.y.max(q.y).max(r.y) - p.y.min(q.y).min(r.y)) <= scale * 0.6
            {
                rejected[j..j + 3].fill(true);
            }
        }
        // Preserve quiet passages between two strong, in-rhythm contacts.
        let mut i = 0;
        while i < hits.len() {
            if !rejected[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < hits.len() && rejected[i] {
                i += 1;
            }
            // A footstep or court bounce can separate the quiet run
            // from a strike, so check beyond the immediate neighbors.
            let strong_before = hits[..start]
                .iter()
                .rev()
                .take_while(|h| hits[start].time - h.time <= 2.)
                .any(|h| h.score >= STRONG_IMPACT);
            let strong_after = hits[i..]
                .iter()
                .take_while(|h| h.time - hits[i - 1].time <= 2.)
                .any(|h| h.score >= STRONG_IMPACT);
            if strong_before && strong_after {
                rejected[start..i].fill(false);
            }
        }
        let mut flags = rejected.into_iter();
        hits.retain(|_| !flags.next().unwrap());
    }

    // Return the dominant moving region only when there is no clear swing
    // or sustained response at another depth. Missing video is inconclusive.
    fn local_motion(&self, time: f64) -> Option<Patch> {
        let mid = (time * 10.).round() as usize;
        let mut window = mid.saturating_sub(3)..(mid + 4).min(self.frames.len());
        let (i, p) = window
            .clone()
            .flat_map(|i| self.frames[i].iter().map(move |&p| (i, p)))
            .max_by(|a, b| a.1.n.total_cmp(&b.1.n))?;
        if self.response(i, p)
            || window.any(|k| {
                self.frames[k]
                    .iter()
                    .any(|&q| q.w >= p.h * 1.5 && self.score(k, q) >= 0.65)
            })
        {
            return None;
        }
        Some(p)
    }

    // A server reaches up from a planted stance and drops back down.
    // Compare against the same player's local scale and foot position.
    pub(crate) fn serve_motion(&self, time: f64) -> bool {
        let mid = (time * 10.).round() as usize;
        let Some(window) = mid.checked_sub(5).and_then(|i| self.frames.get(i..mid + 6)) else {
            return false;
        };
        let dominant =
            |frame: &Vec<Patch>| frame.iter().copied().max_by(|a, b| a.n.total_cmp(&b.n));
        window[4..=7].iter().filter_map(dominant).any(|peak| {
            if peak.h < 20. || peak.n < 65. || peak.w > 1.5 * peak.h {
                return false;
            }
            let planted = |q: Patch| {
                (q.x - peak.x).abs() <= peak.h * 0.55
                    && (q.y + q.h / 2. - peak.y - peak.h / 2.).abs() <= peak.h * 0.3
                    && q.h >= peak.h * 0.45
            };
            let top = peak.y - peak.h / 2.;
            window[..4]
                .iter()
                .filter_map(dominant)
                .filter(|&q| planted(q) && q.y - q.h / 2. >= top + peak.h * 0.1)
                .count()
                >= 2
                && window[8..]
                    .iter()
                    .filter_map(dominant)
                    .any(|q| planted(q) && q.y - q.h / 2. >= top + peak.h * 0.2)
        })
    }

    pub fn support(&self, hits: &[Hit]) -> Vec<usize> {
        let mut options = vec![];
        for (j, hit) in hits.iter().enumerate() {
            let mid = (hit.time * 10.).round() as usize;
            // The vertical serve can fail the horizontal swing-width test.
            if j == 0 && hit.score >= 21. && self.serve_motion(hit.time) {
                options.push((1., mid, j));
            }
            for i in mid.saturating_sub(3)..(mid + 4).min(self.frames.len()) {
                for &p in &self.frames[i] {
                    let strength = self.score(i, p);
                    if strength >= 0.48 {
                        options.push((strength - 0.02 * i.abs_diff(mid) as f32, i, j));
                    }
                }
            }
        }
        options.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut chosen: Vec<(usize, usize)> = vec![];
        for (score, i, j) in options {
            if score >= 0.48 && !chosen.iter().any(|&(k, h)| k.abs_diff(i) < 7 || j == h) {
                chosen.push((i, j));
            }
        }
        chosen.sort_by_key(|&(_, j)| j);
        chosen.into_iter().map(|(_, j)| j).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn taps(count: usize) -> (Tracker, Vec<Hit>) {
        let mut tracker = Tracker {
            frames: vec![vec![]; 10 * (count + 2)],
            ..Default::default()
        };
        let mut hits = vec![];
        for i in 1..=count {
            hits.push(Hit {
                time: i as f64,
                score: 11.,
            });
            for frame in &mut tracker.frames[i * 10..i * 10 + 3] {
                frame.push(Patch {
                    x: 60.,
                    y: 44.,
                    w: 24.,
                    h: 20.,
                    n: 130.,
                });
            }
        }
        (tracker, hits)
    }

    #[test]
    fn two_serves_with_only_soft_retrieval_sounds_have_a_clean_break() {
        let mut t = Tracker::default();
        t.frames = vec![vec![]; 125];
        let body = Patch {
            x: 92.,
            y: 38.,
            w: 20.,
            h: 24.,
            n: 110.,
        };
        for i in [15, 113] {
            for frame in &mut t.frames[i - 5..=i + 5] {
                frame.push(body);
            }
            t.frames[i][0] = Patch {
                h: 36.,
                y: 32.,
                ..body
            };
        }
        let mut hits: Vec<_> = [
            (1.5, 30.),
            (2.7, 15.),
            (4.7, 14.),
            (6.2, 10.),
            (7.2, 10.),
            (8.9, 9.),
            (11.3, 27.),
        ]
        .into_iter()
        .map(|(time, score)| Hit { time, score })
        .collect();
        let clips = crate::group_with(hits.clone(), 9., 16., Some(&t));
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].hits.last().unwrap().time, 2.7);
        assert_eq!(clips[1].hits[0].time, 11.3);
        hits[3].score = 22.;
        let clips = crate::group_with(hits, 9., 16., Some(&t));
        assert!(clips[0].hits.iter().any(|h| h.time == 6.2));
    }

    #[test]
    fn overhead_after_a_reset_preserves_the_preceding_exchange() {
        let mut t = Tracker::default();
        t.frames = vec![vec![]; 120];
        let body = Patch {
            x: 92.,
            y: 38.,
            w: 20.,
            h: 24.,
            n: 110.,
        };
        for frame in &mut t.frames[95..106] {
            frame.push(body);
        }
        assert!(!t.serve_motion(10.));
        t.frames[100][0] = Patch {
            h: 36.,
            y: 32.,
            ..body
        };
        assert!(t.serve_motion(10.));
        let hits: Vec<_> = [(2., 26.), (3.5, 13.), (5.3, 12.), (10., 24.)]
            .into_iter()
            .map(|(time, score)| Hit { time, score })
            .collect();
        let parts = crate::reset::exchanges(hits, Some(&t));
        assert_eq!(parts[0].len(), 3);
        assert_eq!(parts[1][0].time, 10.);
        t.frames[100][0].x += 60.;
        assert!(!t.serve_motion(10.));
        assert!(!t.serve_motion(0.));
        assert!(!t.serve_motion(12.));
    }

    #[test]
    fn repeated_local_taps_do_not_count_toward_minimum() {
        let (t, mut hits) = taps(6);
        assert!(t.support(&hits).len() >= 2);
        let settings = crate::highlight::Settings::default();
        assert!(settings
            .select_with(hits.clone(), 9., 10., Some(&t))
            .is_empty());
        // Four bounces followed by a serve and one return still fall short.
        hits[4].score = 30.;
        hits[5].score = 18.;
        assert!(settings
            .select_with(hits.clone(), 9., 10., Some(&t))
            .is_empty());
        hits[3].score = 26.;
        let rallies = settings.select_with(hits.clone(), 9., 10., Some(&t));
        assert_eq!(rallies.len(), 1);
        assert_eq!(rallies[0].hits.len(), 3);
        assert_eq!(rallies[0].hits[0].time, 4.);
        assert_eq!(rallies[0].start, 4. - settings.before);
        // Without the stroke tracker the basic check is unchanged.
        assert_eq!(settings.select(hits, 9., 10.)[0].hits.len(), 6);
    }

    #[test]
    fn keep_quiet_exchange_between_strong_contacts() {
        let (t, mut hits) = taps(7);
        hits[0].score = 24.;
        hits[6].score = 20.;
        // Extra sounds between the quiet sequence and each loud contact.
        hits[1].time = 1.5;
        hits[5].time = 6.5;
        t.reject_handling(&mut hits);
        assert_eq!(hits.len(), 7);
    }

    #[test]
    fn protect_swing_response_and_lateral_movement() {
        for case in ["swing", "response", "travel", "missing"] {
            let (mut t, mut hits) = taps(3);
            for frame in &mut t.frames[20..23] {
                match case {
                    "swing" => frame[0].w = 40.,
                    "response" => frame.push(Patch {
                        x: 80.,
                        y: 12.,
                        w: 12.,
                        h: 12.,
                        n: 35.,
                    }),
                    "travel" => frame[0].x += 50.,
                    _ => frame.clear(),
                }
            }
            t.reject_handling(&mut hits);
            assert_eq!(hits.len(), 3, "{case}");
        }
    }

    fn impacts() -> [Hit; 3] {
        [1., 1.5, 2.5].map(|time| Hit { time, score: 10. })
    }
    #[test]
    fn steady_translation_cannot_qualify() {
        let mut t = Tracker::default();
        for i in 0..35 {
            t.frames.push(vec![Patch {
                x: i as f32 * 3.,
                y: 30.,
                w: 20.,
                h: 24.,
                n: 170.,
            }]);
        }
        assert!(t.support(&impacts()).is_empty());
    }
    #[test]
    fn one_swing_cannot_support_two_sounds() {
        let mut t = Tracker {
            frames: vec![vec![]; 35],
            ..Default::default()
        };
        let swing = Patch {
            x: 70.,
            y: 45.,
            w: 36.,
            h: 20.,
            n: 220.,
        };
        for i in 10..14 {
            t.frames[i].push(swing);
        }
        assert_eq!(t.support(&impacts()).len(), 1);
        for i in 24..27 {
            t.frames[i].push(Patch { y: 14., ..swing });
        }
        assert_eq!(t.support(&impacts()).len(), 2);
    }
}
