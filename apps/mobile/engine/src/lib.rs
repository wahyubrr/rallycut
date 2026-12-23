//! C bridge used by one serial AVFoundation processing job per handle.
use rallycut_core::{
    group_with,
    highlight::Settings,
    motion::{self, Court},
    strokes::Tracker,
    Analyzer, Hit, Rally,
};
use std::collections::VecDeque;

struct Scan {
    mode: i32,
    motion: bool,
    threshold: f64,
    court: Court,
    audio: Analyzer,
    hits: Vec<Hit>,
    next: usize,
    tracker: Tracker,
    frames: VecDeque<Vec<u8>>,
    index: usize,
    clips: Vec<Rally>,
}
impl Scan {
    fn score(&mut self) {
        let first = self.index - self.frames.len();
        let mut samples = Vec::new();
        for i in motion::samples(self.hits[self.next].time) {
            if let Some(gray) = i.checked_sub(first).and_then(|k| self.frames.get(k)) {
                samples.push(gray.clone());
            }
        }
        let hit = &mut self.hits[self.next];
        hit.score += self.court.evidence(&samples).unwrap_or(f64::NEG_INFINITY);
        self.next += 1;
    }
}
#[no_mangle]
extern "C" fn rc_new(mode: i32, threshold: f64, verify_motion: bool) -> *mut Scan {
    Box::into_raw(Box::new(Scan {
        mode,
        threshold,
        motion: mode == 0 || (mode == 2 && verify_motion),
        court: Court::default(),
        audio: Analyzer::default(),
        hits: vec![],
        next: 0,
        tracker: Tracker::default(),
        frames: VecDeque::new(),
        index: 0,
        clips: vec![],
    }))
}
#[no_mangle]
unsafe extern "C" fn rc_court(p: *mut Scan, left: f64, top: f64, width: f64, height: f64) -> bool {
    let Ok(court) = Court::percent([left, top, width, height]) else {
        return false;
    };
    (*p).court = court;
    true
}
#[no_mangle]
unsafe extern "C" fn rc_free(p: *mut Scan) {
    drop(Box::from_raw(p))
}
#[no_mangle]
unsafe extern "C" fn rc_audio(p: *mut Scan, samples: *const f32, n: usize) {
    (*p).audio.push(std::slice::from_raw_parts(samples, n));
}
#[no_mangle]
unsafe extern "C" fn rc_prepare(p: *mut Scan) -> bool {
    let s = &mut *p;
    s.hits = s.audio.candidates(if s.motion {
        s.threshold - 2.
    } else {
        s.threshold
    });
    s.motion && !s.hits.is_empty()
}
#[no_mangle]
unsafe extern "C" fn rc_frame(p: *mut Scan, base: *const u8, stride: usize) {
    let s = &mut *p;
    let mut rgb = Vec::with_capacity(motion::FRAME_BYTES);
    for y in 0..180 {
        for b in std::slice::from_raw_parts(base.add(y * stride), 320 * 4).chunks_exact(4) {
            rgb.extend_from_slice(&[b[2], b[1], b[0]]);
        }
    }
    let court = s.court;
    let gray = court.grayscale(&rgb).unwrap();
    if s.motion {
        s.tracker.push(court, &gray);
    }
    if s.frames.len() == 9 {
        s.frames.pop_front();
    }
    s.frames.push_back(gray);
    s.index += 1;
    while s.next < s.hits.len() && motion::samples(s.hits[s.next].time)[4] < s.index {
        s.score();
    }
}
#[no_mangle]
unsafe extern "C" fn rc_finish(
    p: *mut Scan,
    duration: f64,
    minimum: usize,
    gap: f64,
    before: f64,
    after: f64,
    bridge: bool,
    strokes: bool,
) -> usize {
    let s = &mut *p;
    if s.motion {
        while s.next < s.hits.len() {
            s.score();
        }
    }
    let hits = std::mem::take(&mut s.hits);
    s.clips = if s.mode == 2 {
        let settings = Settings {
            minimum,
            gap,
            before,
            after,
            bridge,
            motion: s.motion,
            strokes: s.motion && strokes,
        };
        if settings.validate().is_err() {
            return 0;
        }
        settings.select_with(hits, s.threshold, duration, s.motion.then_some(&s.tracker))
    } else {
        group_with(hits, s.threshold, duration, s.motion.then_some(&s.tracker))
    };
    s.clips.len()
}
#[no_mangle]
unsafe extern "C" fn rc_time(p: *mut Scan, i: usize, end: bool) -> f64 {
    let clip = &(&*p).clips[i];
    if end {
        clip.end
    } else {
        clip.start
    }
}

#[test]
fn streaming_matches_batch_motion() {
    unsafe {
        let p = rc_new(0, 9., true);
        let s = &mut *p;
        s.hits = [0., 0.4, 0.7, 1.2]
            .map(|time| Hit { time, score: 12. })
            .to_vec();
        let mut all = vec![];
        for i in 0..14 {
            let mut frame = vec![0u8; 320 * 180 * 4];
            for y in 80..106 {
                for x in 90 + i * 2..108 + i * 2 {
                    frame[4 * (y * 320 + x)..4 * (y * 320 + x) + 3].fill(255);
                }
            }
            let rgb: Vec<_> = frame
                .chunks_exact(4)
                .flat_map(|b| b[..3].iter().copied())
                .collect();
            all.push(Court::default().grayscale(&rgb).unwrap());
            rc_frame(p, frame.as_ptr(), 1280);
        }
        let s = &mut *p;
        while s.next < s.hits.len() {
            s.score();
        }
        for h in &s.hits {
            let frames: Vec<_> = motion::samples(h.time)
                .iter()
                .filter_map(|i| all.get(*i).cloned())
                .collect();
            assert_eq!(
                h.score,
                12. + Court::default()
                    .evidence(&frames)
                    .unwrap_or(f64::NEG_INFINITY)
            );
        }
        rc_free(p);
    }
}

#[test]
fn highlight_respects_audio_only_timing_and_threshold() {
    for (threshold, bridge, expected) in [(9., true, 1), (9., false, 0), (13., true, 0)] {
        unsafe {
            let p = rc_new(2, threshold, false);
            assert!(!(*p).motion);
            (*p).hits = [1., 3.5, 8.5, 11.]
                .map(|time| Hit { time, score: 12. })
                .to_vec();
            assert_eq!(rc_finish(p, 16., 3, 4., 0.5, 2., bridge, true), expected);
            if expected == 1 {
                assert_eq!(rc_time(p, 0, false), 0.5);
                assert_eq!(rc_time(p, 0, true), 13.);
            }
            rc_free(p);
        }
    }
}

#[test]
fn basic_motion_skips_the_stroke_requirement_and_accepts_custom_court() {
    for strokes in [true, false] {
        unsafe {
            let p = rc_new(2, 9., true);
            assert!((*p).motion);
            assert!(!rc_court(p, 10., 50., 95., 50.));
            assert!(rc_court(p, 10., 50., 80., 50.));
            assert_eq!((*p).court.center_y(), 0.75);
            // Simulate three already motion-scored contacts with no verified swings.
            (*p).hits = [1., 2., 3.].map(|time| Hit { time, score: 12. }).to_vec();
            (*p).next = 3;
            assert_eq!(
                rc_finish(p, 8., 3, 4., 1., 1., true, strokes),
                usize::from(!strokes)
            );
            rc_free(p);
        }
    }
}
