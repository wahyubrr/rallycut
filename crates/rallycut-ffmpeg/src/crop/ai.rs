//! Optional local player tracking. Analyze two views of the original frames:
//! a wide court and a small moving region at the far baseline.
use super::{players::Players, Camera, Media, Rally, Result, HZ};
use std::{
    cell::RefCell,
    ffi::{c_char, c_void, CStr, CString},
    io::{self, Read},
    path::Path,
    process::Stdio,
};

const W: usize = 640;
const H: usize = 480;
const N: usize = 6300;
const STEP: usize = HZ / 10;
unsafe extern "C" {
    fn rc_pose_open(
        lib: *const c_char,
        model: *const c_char,
        accelerate: bool,
        error: *mut c_char,
    ) -> *mut c_void;
    fn rc_pose_run(
        handle: *mut c_void,
        pixels: *mut f32,
        output: *mut f32,
        error: *mut c_char,
    ) -> bool;
    fn rc_ball_run(
        handle: *mut c_void,
        pixels: *mut f32,
        output: *mut f32,
        error: *mut c_char,
    ) -> bool;
    fn rc_pose_close(handle: *mut c_void);
}

pub(super) struct Detector {
    handle: *mut c_void,
    pixels: Vec<f32>,
    output: Vec<f32>,
}
impl Drop for Detector {
    fn drop(&mut self) {
        // SAFETY: the only owner of a successful rc_pose_open.
        unsafe { rc_pose_close(self.handle) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Body {
    x: f64,
    height: f64,
    // Wrist positions relative to shoulders in units of body height.
    arms: [Option<[f64; 2]>; 2],
}

#[derive(Clone, Copy)]
struct View {
    x: f64,
    y: f64,
    width: f64,
}

fn failure(error: &[c_char; 512]) -> String {
    // SAFETY: initialized with zeros and written by snprintf with capacity 512.
    format!(
        "Smart AI: {}",
        unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy()
    )
}

pub(crate) fn model_file(filename: &str) -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("Missing application directory")?;
    Ok(dir
        .join(if dir.ends_with("Helpers") {
            "../Resources"
        } else {
            "models"
        })
        .join(filename))
}
impl Detector {
    pub(super) fn open(accelerate: bool) -> Result<RefCell<Self>> {
        Self::load("yolo11n-pose.onnx", 3 * W * H, 56 * N, accelerate)
    }

    fn load(
        filename: &str,
        input_size: usize,
        output_size: usize,
        accelerate: bool,
    ) -> Result<RefCell<Self>> {
        let exe = std::env::current_exe()?;
        let dir = exe.parent().ok_or("Missing application directory")?;
        let lib = dir.join(if dir.ends_with("Helpers") {
            "../Frameworks"
        } else {
            "models"
        });
        let path = |p: &Path| CString::new(p.as_os_str().as_encoded_bytes());
        let lib = path(&lib.join("libonnxruntime.1.22.0.dylib"))?;
        let model = path(&model_file(filename)?)?;
        let mut error = [0; 512];
        // SAFETY: paths are terminated, error has the required 512 bytes.
        let handle =
            unsafe { rc_pose_open(lib.as_ptr(), model.as_ptr(), accelerate, error.as_mut_ptr()) };
        if handle.is_null() {
            return Err(failure(&error).into());
        }
        Ok(RefCell::new(Self {
            handle,
            pixels: vec![0.; input_size],
            output: vec![0.; output_size],
        }))
    }

    fn infer(&mut self, rgb: &[u8], w: usize, h: usize, view: View) -> Result<()> {
        assert_eq!((self.pixels.len(), self.output.len()), (3 * W * H, 56 * N));
        // Bilinear RGB -> planar float. Keep the aspect ratio, padding the
        // wide view when the source has less than 480 rows at this scale.
        let step = view.width / W as f64;
        for row in 0..H {
            let sy = view.y + (row as f64 + 0.5) * step - 0.5;
            let y = (sy as usize).min(h - 1);
            let y1 = (y + 1).min(h - 1);
            let fy = (sy - y as f64).clamp(0., 1.) as f32;
            for col in 0..W {
                let sx = view.x + (col as f64 + 0.5) * step - 0.5;
                let x = (sx as usize).min(w - 1);
                let x1 = (x + 1).min(w - 1);
                let fx = (sx - x as f64).clamp(0., 1.) as f32;
                for k in 0..3 {
                    let sample = |r: usize| {
                        rgb[(r * w + x) * 3 + k] as f32 * (1. - fx)
                            + rgb[(r * w + x1) * 3 + k] as f32 * fx
                    };
                    self.pixels[k * W * H + row * W + col] = if sy < -0.5 || sy >= h as f64 {
                        114. / 255.
                    } else {
                        (sample(y) * (1. - fy) + sample(y1) * fy) / 255.
                    };
                }
            }
        }
        let mut error = [0; 512];
        // SAFETY: buffers have the exact fixed input and checked output sizes
        // from pose_onnx.cpp. Inference is synchronous and exclusively borrowed.
        if !unsafe {
            rc_pose_run(
                self.handle,
                self.pixels.as_mut_ptr(),
                self.output.as_mut_ptr(),
                error.as_mut_ptr(),
            )
        } {
            return Err(failure(&error).into());
        }
        Ok(())
    }

    // One candidate per side, so the best plausible box also suppresses
    // duplicate predictions for the same person.
    fn body(&self, camera: &Camera, view: View, net: f64, far: bool, prior: f64) -> Option<Body> {
        let (w, h) = camera.source;
        let scale = w.min(h) as f64;
        let step = view.width / W as f64;
        let mut best = None;
        let mut score = 0.;
        for i in 0..N {
            let get = |c: usize| self.output[c * N + i] as f64;
            let confidence = get(4);
            if !confidence.is_finite() || !get(3).is_finite() {
                continue;
            }
            if confidence < if far { 0.18 } else { 0.35 } {
                continue;
            }
            let x = (view.x + get(0) * step) / w as f64;
            let y = view.y + get(1) * step;
            let height = get(3) * step;
            let feet = (y + height * 0.5 - net) / scale;
            if !camera
                .court
                .contains_normalized(x as f32, (y / h as f64) as f32)
            {
                continue;
            }
            if far {
                if !(0.018..0.115).contains(&(height / scale))
                    || !(-0.07..0.037).contains(&feet)
                    || get(3) > H as f64 * 0.88
                {
                    continue;
                }
            } else if height < scale * 0.07 || feet < 0.045 {
                continue;
            }
            let rank = confidence / (1. + (x - prior).abs() * 3.);
            if rank <= score {
                continue;
            }
            let joint = |j: usize| {
                let k = 5 + 3 * j;
                (get(k + 2) > 0.45).then(|| [get(k), get(k + 1)])
            };
            let arms = [0, 1].map(|side| {
                let s = joint(5 + side)?;
                let p = joint(9 + side)?;
                Some([(p[0] - s[0]) / get(3), (p[1] - s[1]) / get(3)])
            });
            score = rank;
            best = Some(Body {
                x,
                height: height / w as f64,
                arms,
            });
        }
        best
    }
}

// Discard isolated detections. Compare wrist movement in body coordinates,
// which reduces false swings when a player simply runs across the court.
fn supported(track: &[Option<Body>], i: usize) -> Option<(f64, bool)> {
    let body = track[i]?;
    let mut support = false;
    let mut swing = false;
    for (j, other) in track
        .iter()
        .enumerate()
        .take(i + 3)
        .skip(i.saturating_sub(2))
    {
        let Some(other) = other else { continue };
        if i == j
            || (body.x - other.x).abs() > body.height * 0.9 + 0.025
            || !(0.55..1.82).contains(&(other.height / body.height))
        {
            continue;
        }
        support = true;
        if j.abs_diff(i) == 1 {
            for (a, b) in body.arms.iter().zip(other.arms.iter()) {
                if let (Some([x, y]), Some([u, v])) = (a, b) {
                    let speed = (x - u).hypot(y - v);
                    swing |= (0.16..0.65).contains(&speed)
                        && x.abs().max(u.abs()) > 0.19
                        && y.min(*v) < 0.16;
                }
            }
        }
    }
    support.then_some((body.x, swing))
}

// Fill short pose dropouts only between nearby confirmed positions.
// Never manufacture a wrist movement for an interpolated sample.
fn link(track: &[Option<Body>]) -> Vec<Option<(f64, bool)>> {
    let mut samples: Vec<_> = (0..track.len()).map(|i| supported(track, i)).collect();
    let mut last: Option<(usize, f64)> = None;
    for i in 0..samples.len() {
        if let Some((x, _)) = samples[i] {
            if let Some((start, from)) = last {
                let elapsed = (i - start) * STEP;
                if elapsed <= HZ * 2 && (from - x).abs() < 0.12 {
                    let gap = (i - start) as f64;
                    for (offset, p) in samples[start + 1..i].iter_mut().enumerate() {
                        *p = Some((from + (x - from) * (offset + 1) as f64 / gap, false));
                    }
                }
            }
            last = Some((i, x));
        }
    }
    samples
}

impl Camera {
    pub(super) fn refine_players(
        &self,
        media: &Media,
        path: &Path,
        r: &Rally,
        net: f64,
        focus: &mut [f64],
        obs: &mut [Players],
    ) -> Result<()> {
        let Some(detector) = &self.detector else {
            return Ok(());
        };
        let mut detector = detector.borrow_mut();
        let (w, h) = self.source;
        let net = net * h as f64;
        let scale = w.min(h) as f64;
        let wide = View {
            x: 0.,
            y: (net + scale * 0.08 - w as f64 * 0.375).clamp(
                (h as f64 - w as f64 * 0.75).min(0.),
                (h as f64 - w as f64 * 0.75).max(0.),
            ),
            width: w as f64,
        };
        let bytes = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(3))
            .filter(|n| *n <= 128 * 1024 * 1024)
            .ok_or("Smart AI supports frames up to 128 MiB")?;
        let mut child = media
            .decoder()
            .arg("-ss")
            .arg(r.start.to_string())
            .arg("-i")
            .arg(path)
            .arg("-t")
            .arg((r.end - r.start).to_string())
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                "fps=10:start_time=0,format=rgb24",
                "-f",
                "rawvideo",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdout.take().unwrap();
        let mut rgb = vec![0; bytes];
        let mut near = vec![];
        let mut far = vec![];
        let mut prior = 0.5;
        let result = (|| -> Result<()> {
            loop {
                match pipe.read_exact(&mut rgb) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                    Err(e) => return Err(e.into()),
                }
                let i = (near.len() * STEP).min(focus.len() - 1);
                detector.infer(&rgb, w, h, wide)?;
                let front = detector.body(self, wide, net, false, focus[i]);
                near.push(front);
                let anchor = obs[i].far.unwrap_or(prior);
                let width = scale * 0.22;
                let tight = View {
                    x: (anchor * w as f64 - width / 2.).clamp(0., w as f64 - width),
                    y: net - width * 0.45,
                    width,
                };
                detector.infer(&rgb, w, h, tight)?;
                let back = detector
                    .body(self, tight, net, true, anchor)
                    .filter(|b| front.is_none_or(|a| (a.x - b.x).abs() > a.height * 0.28));
                if let Some(b) = back {
                    prior = b.x;
                }
                far.push(back);
            }
            Ok(())
        })();
        drop(pipe);
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        result?;
        if !status.success() || near.is_empty() {
            return Err("Smart AI could not decode player frames".into());
        }
        let mut counts = [0; 4];
        let near_track = link(&near);
        let far_track = link(&far);
        for i in 0..near.len() {
            let front = near_track[i];
            let back = far_track[i];
            counts[0] += supported(&near, i).is_some() as usize;
            counts[1] += supported(&far, i).is_some() as usize;
            counts[2] += front.is_some_and(|p| p.1) as usize;
            counts[3] += back.is_some_and(|p| p.1) as usize;
            for j in i * STEP..((i + 1) * STEP).min(focus.len()) {
                if let Some((x, _)) = front {
                    focus[j] = x;
                }
                if let Some((x, _)) = back {
                    // Give the identified receiver space even when they pause
                    // before a stroke. Preserve motion evidence during a gap.
                    if supported(&far, i).is_some() || obs[j].far.is_none() {
                        obs[j].far = Some(x);
                        obs[j].receiver_tracked = true;
                    }
                }
                obs[j].stroke = match (front, back) {
                    (Some((_, true)), Some((_, true))) => None,
                    (Some((x, true)), _) | (_, Some((x, true))) => Some(x),
                    _ => None,
                };
            }
        }
        if std::env::var_os("RALLYCUT_AI_STATS").is_some() {
            eprintln!(
                "Smart AI: {} samples, near {} far {}, swing samples near {} far {}",
                near.len(),
                counts[0],
                counts[1],
                counts[2],
                counts[3]
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(x: f64, wrist: f64) -> Option<Body> {
        Some(Body {
            x,
            height: 0.15,
            arms: [Some([wrist, -0.05]), None],
        })
    }

    #[test]
    fn requires_a_track_and_relative_arm_movement() {
        assert!(supported(&[None, body(0.3, 0.2), None], 1).is_none());
        let run = [body(0.2, 0.25), body(0.27, 0.25)];
        assert_eq!(supported(&run, 1), Some((0.27, false)));
        let hit = [body(0.2, -0.25), body(0.21, 0.18)];
        assert_eq!(supported(&hit, 1), Some((0.21, true)));
    }

    #[test]
    fn bridge_occlusion_without_inventing_contact_or_switching_players() {
        let a = body(0.4, 0.3);
        let b = body(0.46, -0.2);
        let c = body(0.8, 0.1);
        let track = link(&[a, a, None, b, b, None, c, c]);
        let (x, swing) = track[2].unwrap();
        assert!((x - 0.43).abs() < 1e-6 && !swing);
        assert!(track[5].is_none());
        let mut gap = vec![None; 30];
        gap[..2].fill(a);
        gap[28..].fill(b);
        assert!(link(&gap)[14].is_none());
    }
}

pub(super) const BALL_STEP: usize = HZ / 5;
const BW: usize = 384;
const BH: usize = 216;
type Point = [f32; 2];
pub(super) struct TrackNet(RefCell<Detector>);

impl TrackNet {
    pub(super) fn open(accelerate: bool) -> Result<Self> {
        Ok(Self(Detector::load(
            "tracknet-ball.onnx",
            9 * BW * BH,
            BW * BH,
            accelerate,
        )?))
    }

    pub(super) fn predict(
        &self,
        camera: &Camera,
        net: Option<usize>,
        frames: [&[u8]; 3],
    ) -> Result<Option<Point>> {
        let mut model = self.0.borrow_mut();
        let (w, h) = (camera.sample_width, camera.sample_height);
        // Use a landscape strip around the net even on a portrait recording.
        let height = ((w * BH + BW / 2) / BW).clamp(1, h);
        let top = (net.unwrap_or(h / 2) + height / 10)
            .saturating_sub(height / 2)
            .min(h - height);
        // TrackNet expects three consecutive frames in newest-first BGR order.
        for (t, frame) in frames.iter().enumerate() {
            for y in 0..BH {
                let sy = (((y as f32 + 0.5) * height as f32 / BH as f32) - 0.5).max(0.);
                let row = sy as usize;
                let fy = sy.fract();
                for x in 0..BW {
                    let sx = (((x as f32 + 0.5) * w as f32 / BW as f32) - 0.5).max(0.);
                    let col = sx as usize;
                    let fx = sx.fract();
                    for k in 0..3 {
                        let sample = |j: usize| {
                            let p = ((top + j) * w + col) * 4 + k;
                            frame[p] as f32 * (1. - fx)
                                + frame[if col + 1 < w { p + 4 } else { p }] as f32 * fx
                        };
                        model.pixels[((t * 3 + k) * BH + y) * BW + x] = (sample(row) * (1. - fy)
                            + sample((row + 1).min(height - 1)) * fy)
                            / 255.;
                    }
                }
            }
        }
        let mut error = [0; 512];
        // SAFETY: TrackNet::open allocates exactly 9x216x384 input floats
        // and one 216x384 plane. The bridge checks output type and dimensions.
        if !unsafe {
            rc_ball_run(
                model.handle,
                model.pixels.as_mut_ptr(),
                model.output.as_mut_ptr(),
                error.as_mut_ptr(),
            )
        } {
            return Err(failure(&error).into());
        }
        Ok(peak(&model.output).and_then(|[x, y]| {
            let px = (x + 0.5) * w as f32 / BW as f32;
            let py = top as f32 + (y + 0.5) * height as f32 / BH as f32;
            camera
                .court
                .contains_normalized(px / w as f32, py / h as f32)
                .then_some([px, py])
        }))
    }
}

// The heatmap is the logit margin of bright over dim intensity classes.
// Require a small cluster, and abstain on competing peaks.
fn peak(map: &[f32]) -> Option<Point> {
    let (i, &strength) = map.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if !strength.is_finite() || strength < 1.5 {
        return None;
    }
    let (x, y) = (i % BW, i / BW);
    let (mut sx, mut sy, mut count) = (0, 0, 0);
    for (j, &v) in map.iter().enumerate() {
        if v <= 0. {
            continue;
        }
        let (a, b) = (j % BW, j / BW);
        if x.abs_diff(a) > 4 || y.abs_diff(b) > 4 {
            if v > strength * 0.8 {
                return None;
            }
            continue;
        }
        sx += a;
        sy += b;
        count += 1;
    }
    (3..=32)
        .contains(&count)
        .then(|| [sx as f32 / count as f32, sy as f32 / count as f32])
}

// Keep a single path. Only interpolate between adjacent observations of
// a consistent flight. Never join unrelated tracks across a missing sample.
pub(super) fn merge_flights(
    predictions: &[(usize, Option<Point>)],
    positions: &mut [Option<Point>],
    scale: f32,
) {
    let mut accepted = 0;
    for triple in predictions.windows(3) {
        let [(i, Some(a)), (j, Some(b)), (k, Some(c))] = triple else {
            continue;
        };
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let vx = c[0] - b[0];
        let vy = c[1] - b[1];
        let speed = dx.hypot(dy).max(vx.hypot(vy));
        if speed < scale * 0.009
            || speed > scale * 0.35
            || (dx - vx).abs() > scale * 0.015 + speed * 0.35
            || (dy - vy).abs() > scale * 0.029 + speed * 0.5
            || (c[0] - a[0]).hypot(c[1] - a[1]) < scale * 0.009
        {
            continue;
        }
        for (start, end, left, right) in [(*i, *j, a, b), (*j, *k, b, c)] {
            for (n, slot) in positions[start..=end].iter_mut().enumerate() {
                let t = n as f32 / (end - start) as f32;
                *slot = Some([
                    left[0] + (right[0] - left[0]) * t,
                    left[1] + (right[1] - left[1]) * t,
                ]);
            }
        }
        accepted += 1;
    }
    if std::env::var_os("RALLYCUT_AI_STATS").is_some() {
        eprintln!(
            "TrackNet: {} samples, {} candidates, {accepted} consistent triples",
            predictions.len(),
            predictions.iter().filter(|p| p.1.is_some()).count()
        );
    }
}

#[cfg(test)]
mod ball_tests {
    use super::*;

    #[test]
    fn require_one_compact_peak() {
        let mut map = vec![-1.; BW * BH];
        map[12] = 4.;
        assert!(peak(&map).is_none());
        map[13] = 3.;
        map[12 + BW] = 2.;
        assert!(peak(&map).is_some());
        map[88] = 3.9;
        assert!(peak(&map).is_none());
    }

    #[test]
    fn link_consistent_samples_without_crossing_a_missing_detection() {
        let mut path = vec![None; 21];
        let samples = [
            (0, Some([30., 90.])),
            (4, Some([42., 80.])),
            (8, Some([54., 73.])),
            (12, None),
            (16, Some([82., 65.])),
            (20, Some([95., 65.])),
        ];
        merge_flights(&samples, &mut path, 540.);
        assert_eq!(path[2], Some([36., 85.]));
        assert_eq!(path[8], Some([54., 73.]));
        assert!(path[9..].iter().all(Option::is_none));
    }

    #[test]
    fn reject_fixed_and_conflicting_predictions() {
        for xs in [[42., 42., 42.], [120., 270., 125.], [15., 24., 400.]] {
            let mut path = vec![None; 9];
            let samples = xs
                .into_iter()
                .enumerate()
                .map(|(i, x)| (4 * i, Some([x, 80.])))
                .collect::<Vec<_>>();
            merge_flights(&samples, &mut path, 540.);
            assert!(path.iter().all(Option::is_none));
        }
    }
}
