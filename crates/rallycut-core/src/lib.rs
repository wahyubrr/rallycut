//! Platform-independent detector. Feed mono 48 kHz PCM, then optionally
//! adjust candidate scores using motion from decoded grayscale frames.
pub mod ball;
pub mod highlight;
pub mod motion;
mod reset;
mod spectrum;
pub mod strokes;

use spectrum::Spectrum;

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub time: f64,
    pub score: f64,
}
#[derive(Debug, Clone)]
pub struct Rally {
    pub start: f64,
    pub end: f64,
    pub hits: Vec<Hit>,
}

pub struct Analyzer {
    spectrum: Spectrum,
    pending: Vec<f32>,
    bands: Vec<[f64; 5]>,
}
impl Default for Analyzer {
    fn default() -> Self {
        Self {
            spectrum: Spectrum::new(),
            pending: Vec::with_capacity(960),
            bands: vec![],
        }
    }
}
impl Analyzer {
    /// Accept arbitrary chunk sizes. Retain five measurements per 20 ms.
    pub fn push(&mut self, mut samples: &[f32]) {
        while !samples.is_empty() {
            let count = (960 - self.pending.len()).min(samples.len());
            self.pending.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            if self.pending.len() == 960 {
                self.bands.push(self.spectrum.measure(&self.pending));
                self.pending.clear();
            }
        }
    }
    pub fn seconds(&self) -> f64 {
        (self.bands.len() * 960 + self.pending.len()) as f64 / 48000.
    }
    pub fn candidates(&self, threshold: f64) -> Vec<Hit> {
        let n = self.bands.len();
        if n < 3 {
            return vec![];
        }
        let mut scores = vec![0.; n];
        for band in 0..5 {
            let sample = |i: isize| self.bands[i.clamp(0, n as isize - 1) as usize][band];
            let mut window: Vec<_> = (-75..=75).map(sample).collect();
            window.sort_by(f64::total_cmp);
            for (i, score) in scores.iter_mut().enumerate() {
                let t = i as isize;
                if i > 0 {
                    let old = sample(t - 76);
                    let new = sample(t + 75);
                    window.remove(window.partition_point(|x| *x < old));
                    window.insert(window.partition_point(|x| *x < new), new);
                }
                let center = (t - 5).max(0);
                let recent = (center - 4..center + 4).map(sample).sum::<f64>() / 8.;
                let level = sample(t);
                *score += (level - recent + 0.35 * (level - window[75])) / 5.;
            }
        }
        let mut peaks: Vec<_> = (1..n - 1)
            .filter(|&i| {
                scores[i] >= threshold - 1.
                    && scores[i] > scores[i - 1]
                    && scores[i] > scores[i + 1]
            })
            .collect();
        peaks.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        let mut blocked = vec![false; n];
        let mut hits = vec![];
        for i in peaks {
            if !blocked[i] {
                blocked[i.saturating_sub(20)..(i + 21).min(n)].fill(true);
                hits.push(Hit {
                    time: i as f64 / 50.,
                    score: scores[i],
                });
            }
        }
        hits.sort_by(|a, b| a.time.total_cmp(&b.time));
        hits
    }
}

pub fn group(hits: Vec<Hit>, threshold: f64, duration: f64) -> Vec<Rally> {
    group_with(hits, threshold, duration, None)
}

pub fn group_with(
    mut hits: Vec<Hit>,
    threshold: f64,
    duration: f64,
    tracker: Option<&strokes::Tracker>,
) -> Vec<Rally> {
    hits.retain(|h| h.score >= threshold);
    reset::exchanges(hits, tracker)
        .into_iter()
        .flat_map(|part| group_exchange(part, threshold, duration))
        .collect()
}

fn group_exchange(hits: Vec<Hit>, threshold: f64, duration: f64) -> Vec<Rally> {
    let mut groups: Vec<Vec<Hit>> = vec![];
    for hit in hits {
        if let Some(last) = groups.last_mut() {
            let mut gaps: Vec<_> = last
                .windows(2)
                .rev()
                .take(5)
                .map(|w| w[1].time - w[0].time)
                .collect();
            gaps.sort_by(f64::total_cmp);
            let n = gaps.len();
            let limit = if n < 2 {
                3.6
            } else {
                (2.3 * (gaps[n / 2] + gaps[(n - 1) / 2]) / 2.).clamp(2.5, 4.5)
            };
            if hit.time - last.last().unwrap().time <= limit {
                last.push(hit);
                continue;
            }
        }
        groups.push(vec![hit]);
    }
    let mut rallies: Vec<Rally> = vec![];
    for hits in groups {
        let minimum = threshold + if hits.len() == 1 { 4. } else { 2. };
        if !hits.iter().any(|h| h.score >= minimum) {
            continue;
        }
        let start = (hits[0].time - 1.7).max(0.);
        let end = (hits.last().unwrap().time + 1.6).min(duration);
        if let Some(prev) = rallies.last_mut() {
            if start < prev.end {
                prev.end = end;
                prev.hits.extend(hits);
                continue;
            }
        }
        rallies.push(Rally { start, end, hits });
    }
    rallies
}
