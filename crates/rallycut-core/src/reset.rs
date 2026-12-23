//! Break chains of preparation sounds before a likely new serve.
use crate::{strokes::Tracker, Hit};

pub(crate) fn exchanges(hits: Vec<Hit>, tracker: Option<&Tracker>) -> Vec<Vec<Hit>> {
    let mut out = Vec::new();
    let mut current: Vec<Hit> = Vec::new();
    for hit in hits {
        if restart(&current, hit, tracker) {
            // Between two visible serve attempts, soft sounds can continue
            // through the entire reset (retrieval, footsteps and bounces).
            // Only look back farther when no other firm contact intervenes.
            let repeated_serve = tracker.is_some_and(|t| {
                current
                    .iter()
                    .rev()
                    .take_while(|p| hit.time - p.time <= 10.)
                    .find(|p| p.score >= 16.)
                    .is_some_and(|p| p.score >= 21. && t.serve_motion(p.time))
            });
            let lookback = if repeated_serve { 10. } else { 5. };
            // Preserve a possible quiet reply to the last firm contact.
            let mut keep = current.len();
            let mut next = hit.time;
            // An existing pause already separates the preceding exchange.
            while keep > 0
                && next - current[keep - 1].time < 3.5
                && hit.time - current[keep - 1].time <= lookback
                && current[keep - 1].score < 16.
            {
                keep -= 1;
                next = current[keep].time;
            }
            if keep > 0 && current[keep - 1].score >= 16. {
                let reply = (current[keep - 1].time + 2.1).min(hit.time - 3.5);
                while keep < current.len() && current[keep].time <= reply {
                    keep += 1;
                }
            }
            current.truncate(keep);
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        }
        current.push(hit);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn restart(prev: &[Hit], hit: Hit, tracker: Option<&Tracker>) -> bool {
    if hit.score < 21. || !prev.last().is_some_and(|p| hit.time - p.time <= 5.) {
        return false;
    }
    let mut later = hit.time;
    let mut longest = 0.0_f64;
    let mut shortest = f64::INFINITY;
    for p in prev.iter().rev().take_while(|p| hit.time - p.time <= 5.) {
        if p.score >= 16. && hit.time - p.time < 4.8 {
            return false;
        }
        longest = longest.max(later - p.time);
        shortest = shortest.min(later - p.time);
        later = p.time;
    }
    if let Some(t) = tracker {
        return t.serve_motion(hit.time);
    }
    // Audio alone cannot identify a serve. Require a pronounced pause
    // and a break in cadence to avoid splitting a quiet, regular rally.
    hit.score >= 23. && longest >= 1.8 && longest > shortest * 1.8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(samples: &[(f64, f64)]) -> Vec<Hit> {
        samples
            .iter()
            .map(|&(time, score)| Hit { time, score })
            .collect()
    }

    #[test]
    fn fast_separates_attempts_but_keeps_a_quiet_return() {
        let data = hits(&[(1., 28.), (2., 12.), (4., 10.), (4.5, 11.), (7.5, 28.)]);
        let clips = crate::group(data, 9., 12.);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].hits.last().unwrap().time, 2.);
        assert_eq!(clips[1].hits[0].time, 7.5);
        assert!(clips[0].end < clips[1].start);
    }

    #[test]
    fn quiet_regular_rally_and_recent_strong_return_prevent_audio_reset() {
        for data in [
            hits(&[(1., 11.), (3., 10.), (5., 12.), (7., 28.)]),
            hits(&[(1., 11.), (2., 18.), (2.5, 10.), (5., 29.)]),
        ] {
            assert_eq!(exchanges(data, None)[0].len(), 4);
        }
    }

    #[test]
    fn minimum_is_checked_separately_on_either_side_of_a_reset() {
        let data = hits(&[
            (1., 28.),
            (2., 12.),
            (4., 10.),
            (4.5, 11.),
            (7.5, 28.),
            (8.5, 17.),
        ]);
        assert!(crate::highlight::Settings::default()
            .select(data, 9., 12.)
            .is_empty());
    }
}
