use crate::{Hit, Rally};
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub minimum: usize,
    pub gap: f64,
    pub before: f64,
    pub after: f64,
    pub bridge: bool,
    pub motion: bool,
    pub strokes: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            minimum: 3,
            gap: 4.,
            before: 2.5,
            after: 2.5,
            bridge: true,
            motion: true,
            strokes: true,
        }
    }
}
impl Settings {
    pub fn validate(self) -> Result<(), &'static str> {
        if !(3..=30).contains(&self.minimum) {
            return Err("Choose 3–30 minimum hits");
        }
        if !(2.0..=8.).contains(&self.gap) {
            return Err("Choose a hit gap of 2–8 seconds");
        }
        if ![self.before, self.after]
            .iter()
            .all(|s| (0.0..=10.).contains(s))
        {
            return Err("Choose 0–10 seconds of padding per side");
        }
        Ok(())
    }
    // A longer interval must match two beats of the exchange. Require
    // a normal interval on each side, and never infer an extra hit.
    fn connects(self, prev: &[Hit], next: &[Hit]) -> bool {
        let last = prev.last().unwrap().time;
        let gap = next[0].time - last;
        if gap <= self.gap {
            return true;
        }
        if !self.bridge || gap > self.gap * 1.6 || prev.len() < 2 || next.len() < 2 {
            return false;
        }
        let beat = gap / 2.;
        [
            last - prev[prev.len() - 2].time,
            next[1].time - next[0].time,
        ]
        .iter()
        .all(|&interval| interval <= self.gap && (interval - beat).abs() <= beat * 0.3)
    }
    pub fn select(self, hits: Vec<Hit>, threshold: f64, duration: f64) -> Vec<Rally> {
        self.select_with(hits, threshold, duration, None)
    }
    pub fn select_with(
        self,
        hits: Vec<Hit>,
        threshold: f64,
        duration: f64,
        tracker: Option<&crate::strokes::Tracker>,
    ) -> Vec<Rally> {
        let mut hits: Vec<_> = hits
            .into_iter()
            .filter(|h| h.score >= threshold && h.time >= 0. && h.time <= duration)
            .collect();
        let verifier = tracker.filter(|_| self.strokes);
        if let Some(t) = verifier {
            t.reject_handling(&mut hits);
        }
        let mut rallies = Vec::new();
        for hits in crate::reset::exchanges(hits, tracker) {
            let mut first = 0;
            for end in 1..=hits.len() {
                let group = &hits[first..end];
                if end < hits.len() && self.connects(group, &hits[end..]) {
                    continue;
                }
                if group.len() >= self.minimum {
                    let group = if let Some(t) = verifier {
                        let support = t.support(group);
                        let Some(verified) = confirmed(group, &support, self.minimum, self.gap)
                        else {
                            first = end;
                            continue;
                        };
                        verified
                    } else {
                        group
                    };
                    rallies.push(Rally {
                        start: (group[0].time - self.before).max(0.),
                        end: (group.last().unwrap().time + self.after).min(duration),
                        hits: group.to_vec(),
                    });
                }
                first = end;
            }
        }
        // Qualify before padding. Share overlapping handles between
        // neighboring highlights so the combined export never repeats frames.
        for i in 1..rallies.len() {
            let (left, right) = rallies.split_at_mut(i);
            let (a, b) = (&mut left[i - 1], &mut right[0]);
            if a.end > b.start {
                let mid = (a.hits.last().unwrap().time + b.hits[0].time) / 2.;
                let cut = mid.clamp(b.start, a.end);
                a.end = cut;
                b.start = cut;
            }
        }
        rallies
    }
}
// Keep weak contacts in the middle of a rally. Trim only long runs of
// unsupported contacts before or after the confirmed exchange.
fn confirmed<'a>(
    hits: &'a [Hit],
    support: &[usize],
    minimum: usize,
    gap: f64,
) -> Option<&'a [Hit]> {
    if support.len() < 2 {
        return None;
    }
    let first = support[0];
    let last = *support.last()?;
    let mut a = 0;
    let mut b = hits.len();
    if first >= 2 && hits[first].time - hits[0].time > gap {
        a = first - usize::from(hits[first].time - hits[first - 1].time <= 1.4);
    }
    if b - last > 2 && hits[b - 1].time - hits[last].time > gap {
        b = last + 1 + usize::from(hits[last + 1].time - hits[last].time <= 1.4);
    }
    while b - a < minimum {
        if b == hits.len()
            || (a > 0 && hits[a].time - hits[a - 1].time < hits[b].time - hits[b - 1].time)
        {
            a -= 1
        } else {
            b += 1
        }
    }
    Some(&hits[a..b])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(s: Settings, times: &[f64]) -> Vec<Rally> {
        s.select(
            times.iter().map(|&time| Hit { time, score: 10. }).collect(),
            9.,
            30.,
        )
    }
    #[test]
    fn three_hits_keep_full_exchange() {
        let r = run(Settings::default(), &[0., 2., 9., 11., 13., 15., 25.]);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].start, r[0].end), (6.5, 17.5));
        assert_eq!(r[0].hits.len(), 4);
        assert_eq!(run(Settings::default(), &[0., 2., 4.]).len(), 1);
    }
    #[test]
    fn missing_impact_is_never_counted() {
        let t = &[1., 3.5, 8.5, 11.];
        let mut s = Settings::default();
        assert_eq!(run(s, t)[0].hits.len(), 4);
        s.minimum = 5;
        assert!(run(s, t).is_empty());
        s.minimum = 3;
        s.bridge = false;
        assert!(run(s, t).is_empty());
    }
    #[test]
    fn padding_cannot_qualify_short_points() {
        let s = Settings::default();
        assert!(run(s, &[1., 2., 6.5, 7.5]).is_empty());
        let r = run(s, &[0., 1., 2., 6.5, 7.5, 8.5]);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].end, r[1].start);
        assert_eq!(r[0].start, 0.);
    }

    #[test]
    fn trim_unconfirmed_lead_but_preserve_quiet_returns() {
        let hits: Vec<_> = [
            136.94, 137.46, 138.10, 139.86, 141.20, 142.14, 143.64, 145.62, 147.18, 148.42, 149.78,
        ]
        .into_iter()
        .map(|time| Hit { time, score: 10. })
        .collect();
        assert!(confirmed(&hits, &[6], 3, 2.5).is_none());
        let kept = confirmed(&hits, &[6, 10], 3, 2.5).unwrap();
        assert_eq!(kept.len(), 5);
        assert_eq!(kept[0].time, 143.64);
        assert_eq!(kept[4].time, 149.78);
    }
}
