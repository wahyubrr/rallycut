//! Plan the horizontal camera track before encoding. The rectangle's size
//! and top edge are computed only once per original recording.
#[cfg(player_ai)]
mod ai;
mod players;
use super::*;
use rallycut_core::ball::{CropTracker, HZ};
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub enum Orientation {
    Landscape,
    Portrait,
}

#[derive(Clone, Copy)]
pub struct Crop {
    pub orientation: Orientation,
    pub zoom: f64,
    pub vertical: Option<u8>,
    pub court: Court,
    pub trail: bool,
    pub player_ai: bool,
    pub tracknet: bool,
}

pub(super) struct Camera {
    width: usize,
    height: usize,
    top: usize,
    travel: usize,
    sample_width: usize,
    sample_height: usize,
    court: Court,
    trail: bool,
    source: (usize, usize),
    #[cfg(player_ai)]
    detector: Option<std::cell::RefCell<ai::Detector>>,
    #[cfg(player_ai)]
    tracknet: Option<ai::TrackNet>,
}

impl Camera {
    pub(super) fn needs_analysis(&self) -> bool {
        self.travel > 0 || self.trail
    }

    #[cfg(test)]
    fn new(w: usize, h: usize, options: Crop) -> Result<Self> {
        Self::configured(w, h, options, false)
    }
    fn configured(w: usize, h: usize, options: Crop, _accelerate: bool) -> Result<Self> {
        if !(1.0..=3.0).contains(&options.zoom) {
            return Err("Fixed zoom must be between 1 and 3".into());
        }
        let (a, b) = match options.orientation {
            Orientation::Portrait => (9, 16),
            Orientation::Landscape => (16, 9),
        };
        let unit = ((w as f64 / a as f64).min(h as f64 / b as f64) / options.zoom) as usize & !1;
        if unit < 2 {
            return Err("Input is too small for this crop".into());
        }
        let (width, height) = (unit * a, unit * b);
        let top = match options.vertical {
            None => {
                ((h as f64 * options.court.center_y() - height as f64 / 2.).round() as usize)
                    .min(h - height)
                    & !1
            }
            Some(percent @ 0..=100) => ((h - height) / 2 * percent as usize + 50) / 100 * 2,
            Some(_) => return Err("Vertical position must be 0–100".into()),
        };
        #[cfg(not(player_ai))]
        if options.player_ai || options.tracknet {
            return Err("This build does not include Smart AI".into());
        }
        let scale = 960. / w.max(h) as f64;
        Ok(Self {
            width,
            height,
            top,
            travel: (w - width) & !1,
            sample_width: (w as f64 * scale).round().max(1.) as usize,
            sample_height: (h as f64 * scale).round().max(1.) as usize,
            court: options.court,
            trail: options.trail,
            source: (w, h),
            #[cfg(player_ai)]
            tracknet: if options.tracknet && (w - width >= 2 || options.trail) {
                Some(ai::TrackNet::open(_accelerate)?)
            } else {
                None
            },
            #[cfg(player_ai)]
            detector: if options.player_ai && w - width >= 2 {
                Some(ai::Detector::open(_accelerate)?)
            } else {
                None
            },
        })
    }

    // Weight the largest moving region in the court. Ignore whole-frame
    // changes and favor sustained activity over small background flicker.
    fn focus(&self, frame: &[u8], prev: &[u8], last: f64) -> Option<f64> {
        let w = self.sample_width;
        let h = self.sample_height;
        let mut bins = [0usize; 64];
        let mut samples = 0;
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                if !self
                    .court
                    .contains_normalized(x as f32 / w as f32, y as f32 / h as f32)
                {
                    continue;
                }
                samples += 1;
                let i = (y * w + x) * 4 + 1;
                if frame[i].abs_diff(prev[i]) > 26 {
                    bins[x * 64 / w] += 1;
                }
            }
        }
        let count: usize = bins.iter().sum();
        if count < 12 || count * 5 > samples {
            return None;
        }
        let mut best = 0.;
        let mut target = None;
        for (i, region) in bins.windows(9).enumerate() {
            let mass: usize = region.iter().sum();
            if mass * 5 < count {
                continue;
            }
            let mean = region
                .iter()
                .enumerate()
                .map(|(j, n)| (i + j) * n)
                .sum::<usize>() as f64
                / mass as f64;
            let x = (mean + 0.5) / 64.;
            let weight = mass as f64 / (1. + (x - last).abs());
            if weight > best {
                best = weight;
                target = Some(x);
            }
        }
        target
    }

    // Draw in source coordinates before panning so every mark stays anchored
    // to the court. Reuse a fixed set of markers, fading over half a second.
    fn with_trail(&self, points: &[Option<[f32; 2]>], crop: String) -> String {
        const N: usize = HZ / 2;
        let (w, h) = self.source;
        let size = (self.width.min(self.height) / 110).clamp(4, 16);
        let mut commands = String::new();
        let mut filters = String::new();
        for age in 0..N {
            let opacity = 0.95 * (N - age) as f32 / N as f32;
            write!(
                filters,
                "drawbox@dot{age}=x=iw:y=0:w={size}:h={size}:color=0xDBFF38@{opacity:.3}:t=fill,"
            )
            .unwrap();
        }
        let mut visible = [false; N];
        let mut start = 0;
        for i in 1..points.len() {
            // Discard the previous trail on reacquisition or a sudden jump.
            if let Some([x, y]) = points[i - 1] {
                let continuous =
                    i >= 2 && points[i - 2].is_some_and(|[a, b]| (x - a).hypot(y - b) <= 115.);
                if !continuous {
                    start = i - 1;
                }
            }
            let mut separator = "";
            for (age, shown) in visible.iter_mut().enumerate().take(i) {
                let j = i - age - 1;
                let point = points[j].filter(|_| j >= start);
                if point.is_none() && !*shown {
                    continue;
                }
                *shown = point.is_some();
                if separator.is_empty() {
                    write!(commands, "{:.6} ", i as f64 / HZ as f64).unwrap();
                }
                if let Some([x, y]) = point {
                    let x = (x as f64 * w as f64 / self.sample_width as f64).round() as isize
                        - size as isize / 2;
                    let y = (y as f64 * h as f64 / self.sample_height as f64).round() as isize
                        - size as isize / 2;
                    write!(
                        commands,
                        "{separator}drawbox@dot{age} x {x},drawbox@dot{age} y {y}"
                    )
                    .unwrap();
                } else {
                    write!(commands, "{separator}drawbox@dot{age} x iw").unwrap();
                }
                separator = ",";
            }
            if !separator.is_empty() {
                commands.push(';');
            }
        }
        if commands.is_empty() {
            crop
        } else {
            format!("sendcmd=c='{commands}',{filters}{crop}")
        }
    }

    fn offsets(&self, attention: &[f64]) -> Vec<f64> {
        // A symmetric look-ahead gives the virtual camera time to follow
        // lateral play without reacting to every step or racquet flash.
        let mut positions = vec![];
        let mut center = 0.5;
        let full = (self.width + self.travel) as f64;
        let dead = self.width as f64 * 0.055;
        let limit = full * 0.60 / HZ as f64;
        for i in 0..attention.len() {
            let (mut sum, mut weights) = (0., 0.);
            for offset in -8isize..=8 {
                let j = i.saturating_add_signed(offset).min(attention.len() - 1);
                let weight = (9 - offset.abs()) as f64;
                sum += attention[j] * weight;
                weights += weight;
            }
            let target =
                (sum / weights * full - self.width as f64 / 2.).clamp(0., self.travel as f64);
            if i == 0 {
                center = target;
            }
            let delta = target - center;
            center += ((delta.abs() - dead).max(0.) * delta.signum()).clamp(-limit, limit);
            positions.push(center);
        }
        positions
    }
    fn filter(&self, attention: &[f64]) -> String {
        let fixed = format!(
            "crop=w={}:h={}:x=0:y={},setsar=1",
            self.width, self.height, self.top
        );
        if self.travel == 0 {
            return fixed;
        }
        let positions = self.offsets(attention);
        let mut commands = String::new();
        let mut previous = None;
        for (i, &x) in positions.iter().enumerate() {
            let next = positions.get(i + 1).copied().unwrap_or(x);
            for sub in 0..3 {
                let left = (((x + (next - x) * sub as f64 / 3.) / 2.).round() as usize * 2)
                    .min(self.travel);
                if previous != Some(left) {
                    let t = (3 * i + sub) as f64 / (3 * HZ) as f64;
                    write!(commands, "{t:.6} crop x {left};").unwrap();
                    previous = Some(left);
                }
            }
        }
        format!("sendcmd=c='{commands}',{fixed}")
    }
}

struct CameraPlan {
    focus: Vec<f64>,
    positions: Vec<Option<[f32; 2]>>,
}

impl CameraPlan {
    fn filter(&self, camera: &Camera, trail: bool) -> String {
        let crop = camera.filter(&self.focus);
        if trail {
            camera.with_trail(&self.positions, crop)
        } else {
            crop
        }
    }
}

impl Media {
    /// Desktop preview returns either a single RGBA still or up to five
    /// seconds of RGBA at 20 fps. Both use the same pan planner as export.
    pub fn preview(
        &self,
        path: &Path,
        mut crop: Crop,
        percent: u8,
        playback: bool,
    ) -> Result<Vec<u8>> {
        if playback {
            crop.trail = false;
        }
        if percent > 99 {
            return Err("Preview percent must be 0–99".into());
        }
        let camera = self.camera(path, crop)?;
        let mut window = self.whole_recording(path)?.rally;
        let time = (window.end * percent as f64 / 100.).min((window.end - 0.1).max(0.));
        window.start = (time - 0.7).max(0.);
        window.end = window.end.min(time + if playback { 5.6 } else { 0.6 });
        let (long, short, frames, rate) = if playback {
            (384, 216, "100", "fps=20,")
        } else {
            (512, 288, "1", "")
        };
        let (w, h) = match crop.orientation {
            Orientation::Landscape => (long, short),
            Orientation::Portrait => (short, long),
        };
        let tmp = tempfile::tempdir()?;
        let script = tmp.path().join("preview.txt");
        let filter = self.pan(path, &window, &camera, |_| {})?;
        fs::write(
            &script,
            format!("{filter},{rate}scale={w}:{h}:flags=bilinear,format=rgba"),
        )?;
        let pixels = output(
            self.decoder()
                .arg("-ss")
                .arg(window.start.to_string())
                .arg("-i")
                .arg(path)
                .args(["-map", "0:v:0", "-an", "-/filter:v"])
                .arg(script)
                .arg("-ss")
                .arg((time - window.start).to_string())
                .args(["-frames:v", frames, "-f", "rawvideo", "-"]),
        )?;
        if pixels.is_empty() || pixels.len() % (w * h * 4) != 0 {
            return Err("No preview frame at this position".into());
        }
        Ok(pixels)
    }

    pub fn whole_recording(&self, path: &Path) -> Result<Cut> {
        let duration = String::from_utf8(output(
            self.command("ffprobe")
                .args([
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "default=nw=1:nk=1",
                ])
                .arg(path),
        )?)?
        .trim()
        .parse::<f64>()?;
        if !duration.is_finite() || duration <= 0. {
            return Err("Invalid video duration".into());
        }
        Ok(Cut::from(Rally {
            start: 0.,
            end: duration,
            hits: vec![],
        }))
    }
    fn dimensions(&self, path: &Path) -> Result<(usize, usize)> {
        let metadata = output(
            self.command("ffprobe")
                .args([
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=width,height:stream_side_data=rotation",
                    "-of",
                    "default=nw=1",
                ])
                .arg(path),
        )?;
        display_dimensions(std::str::from_utf8(&metadata)?)
    }
    pub(super) fn camera(&self, path: &Path, crop: Crop) -> Result<Camera> {
        let (w, h) = self.dimensions(path)?;
        Camera::configured(w, h, crop, self.accelerate)
    }
    pub(super) fn pan(
        &self,
        path: &Path,
        r: &Rally,
        camera: &Camera,
        progress: impl FnMut(f64),
    ) -> Result<String> {
        let plan = self.camera_plan(path, r, camera, progress)?;
        Ok(plan.filter(camera, camera.trail))
    }

    fn camera_plan(
        &self,
        path: &Path,
        r: &Rally,
        camera: &Camera,
        mut progress: impl FnMut(f64),
    ) -> Result<CameraPlan> {
        if !camera.needs_analysis() {
            return Ok(CameraPlan {
                focus: vec![],
                positions: vec![],
            });
        }
        let (w, h) = (camera.sample_width, camera.sample_height);
        let mut child = self
            .decoder()
            .arg("-ss")
            .arg(r.start.to_string())
            .arg("-i")
            .arg(path)
            .args([
                "-t",
                &(r.end - r.start).to_string(),
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                &format!("fps={HZ}:start_time=0,scale={w}:{h}:flags=bilinear,format=bgra"),
                "-f",
                "rawvideo",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdout.take().unwrap();
        let mut frame = vec![0; w * h * 4];
        let mut prev = frame.clone();
        let mut before = frame.clone();
        let mut ball = CropTracker::default();
        let mut focus = vec![];
        let mut positions = vec![];
        #[cfg(player_ai)]
        let mut predictions = Vec::new();
        #[cfg(player_ai)]
        let mut patches = vec![];
        let mut observations = vec![];
        let mut net = None;
        let mut player = 0.5;
        let mut seen = false;
        loop {
            match pipe.read_exact(&mut frame) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e.into());
                }
            }
            if !focus.is_empty() {
                if let Some(x) = camera.focus(&frame, &prev, player) {
                    if !seen {
                        focus.fill(x);
                        seen = true;
                    }
                    player = x;
                }
            }
            if focus.len() % HZ == 0 {
                net = camera.net_row(&frame).or(net);
            }
            #[cfg(player_ai)]
            if let Some(model) = &camera.tracknet {
                let index = focus.len();
                if index >= 2 && (index - 2) % ai::BALL_STEP == 0 {
                    match model.predict(camera, net, [&frame, &prev, &before]) {
                        Ok(point) => predictions.push((index, point)),
                        Err(e) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Err(e);
                        }
                    }
                }
            }
            observations.push(match net {
                Some(row) if focus.len() >= 2 => camera.players(row, &frame, &before),
                _ => players::Players::default(),
            });
            focus.push(player);
            if focus.len() % 4 == 0 {
                progress((focus.len() as f64 / HZ as f64 / (r.end - r.start)).min(1.0));
            }
            positions.push(None);
            // The newest sample supplies the background after the ball passes.
            // Backfill only a unique path that agrees with overlapping tracks.
            if positions.len() >= 3 {
                if let Some(path) = ball.track(&before, &prev, &frame, camera.court, w, h) {
                    let end = positions.len() - 1;
                    let samples = &mut positions[end - 3..end];
                    if samples
                        .iter()
                        .zip(path)
                        .all(|(slot, p)| slot.is_none() || *slot == Some(p))
                    {
                        for (slot, p) in samples.iter_mut().zip(path) {
                            *slot = Some(p);
                        }
                    }
                }
                #[cfg(player_ai)]
                if camera.tracknet.is_some() {
                    patches.push(ball.observations().to_vec());
                }
            }
            std::mem::swap(&mut before, &mut prev);
            std::mem::swap(&mut prev, &mut frame);
        }
        if !child.wait()?.success() || focus.is_empty() {
            return Err("Could not analyze camera movement".into());
        }
        #[cfg(player_ai)]
        if camera.tracknet.is_some() {
            ai::merge_flights(&predictions, &mut positions, w.min(h) as f32);
            // A bounce can fall between TrackNet observations. Snap a
            // predicted position to a unique nearby moving ball in that
            // exact frame. Never fill a missing track from colour alone.
            for (point, candidates) in positions.iter_mut().skip(1).zip(patches) {
                let Some([x, y]) = *point else { continue };
                let mut nearby = candidates
                    .into_iter()
                    .filter(|[u, v]| (x - u).hypot(y - v) < 0.08 * w.min(h) as f32);
                if let (Some(p), None) = (nearby.next(), nearby.next()) {
                    *point = Some(p);
                }
            }
        }
        let horizontal: Vec<_> = positions
            .iter()
            .map(|p| p.map(|xy| xy[0] as f64 / w as f64))
            .collect();
        #[cfg(player_ai)]
        camera.refine_players(
            self,
            path,
            r,
            net.map_or(0.5, |y| y as f64 / h as f64),
            &mut focus,
            &mut observations,
        )?;
        camera.frame_exchange(&mut focus, &observations);
        follow_flight(&mut focus, &horizontal);
        Ok(CameraPlan { focus, positions })
    }
}

// Follow confirmed ball flight first, then ease back to the players.
fn follow_flight(focus: &mut [f64], positions: &[Option<f64>]) {
    let mut last = None;
    for (i, &point) in positions.iter().enumerate() {
        if let Some(x) = point {
            if let Some((start, left)) = last {
                if i - start <= HZ {
                    for j in start + 1..i {
                        focus[j] = left + (x - left) * (j - start) as f64 / (i - start) as f64;
                    }
                }
            }
            focus[i] = x;
            last = Some((i, x));
        } else if let Some((start, left)) = last {
            // Hold briefly through occlusion, then ease back over half a second.
            let weight = (1.5 - 2. * (i - start) as f64 / HZ as f64).clamp(0., 1.);
            focus[i] += weight * (left - focus[i]);
        }
    }
}

fn display_dimensions(metadata: &str) -> Result<(usize, usize)> {
    let field = |name: &str| {
        metadata
            .lines()
            .find_map(|l| l.strip_prefix(name)?.parse::<i32>().ok())
    };
    let mut w = field("width=").ok_or("Missing video width")?;
    let mut h = field("height=").ok_or("Missing video height")?;
    if w <= 0 || h <= 0 {
        return Err("Invalid video dimensions".into());
    }
    if field("rotation=").unwrap_or(0).rem_euclid(180) == 90 {
        std::mem::swap(&mut w, &mut h);
    }
    Ok((w as usize, h as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ball_overrides_foreground_and_bridges_short_gaps() {
        let mut focus = [0.05; 25];
        let mut positions = [None; 25];
        positions[0] = Some(0.6);
        positions[6] = Some(0.9);
        follow_flight(&mut focus, &positions);
        assert_eq!(focus[0], 0.6);
        assert!((focus[3] - 0.75).abs() < 1e-6);
        assert_eq!(focus[6], 0.9);
        assert!((focus[10] - 0.9).abs() < 1e-6);
        assert_eq!(focus[24], 0.05);
    }

    #[test]
    fn trail_resets_on_reacquisition_even_without_pan() {
        let camera = Camera::new(1920, 1080, options(Orientation::Landscape, 1.)).unwrap();
        let crop = camera.filter(&[]);
        assert_eq!(camera.with_trail(&[None; 20], crop.clone()), crop);
        let trail = camera.with_trail(
            &[Some([20., 50.]), None, Some([300., 100.]), None],
            crop.clone(),
        );
        assert!(trail.contains("drawbox@dot1 x iw"));
        assert!(!trail.contains("drawbox@dot2 x 32"));
        assert!(trail.ends_with(&crop));
    }

    fn options(orientation: Orientation, zoom: f64) -> Crop {
        Crop {
            orientation,
            zoom,
            court: Court::default(),
            trail: false,
            player_ai: false,
            tracknet: false,
            vertical: None,
        }
    }

    #[test]
    fn vertical_position_uses_available_height_without_changing_pan_or_zoom() {
        let mut crop = options(Orientation::Landscape, 2.);
        for (percent, top) in [(0, 0), (50, 270), (100, 540)] {
            crop.vertical = Some(percent);
            let camera = Camera::new(1920, 1080, crop).unwrap();
            assert_eq!(
                (camera.width, camera.height, camera.travel, camera.top),
                (960, 540, 960, top)
            );
            crop.zoom = 1.;
            assert_eq!(Camera::new(1920, 1080, crop).unwrap().top, 0);
            crop.zoom = 2.;
        }
        crop.vertical = Some(101);
        assert!(Camera::new(1920, 1080, crop).is_err());
    }

    #[test]
    fn rotated_input_and_full_width() {
        let (w, h) = display_dimensions("width=1920\nheight=1080\nrotation=-90").unwrap();
        let camera = Camera::new(w, h, options(Orientation::Portrait, 1.)).unwrap();
        assert_eq!(camera.filter(&[]), "crop=w=1080:h=1920:x=0:y=0,setsar=1");
        let wide = Camera::new(w, h, options(Orientation::Landscape, 1.25)).unwrap();
        assert_eq!((wide.width, wide.height), (864, 486));
        assert!(wide.top + wide.height <= h);
        assert!(Camera::new(w, h, options(Orientation::Portrait, 3.1)).is_err());
    }

    #[test]
    fn pan_changes_only_horizontal_offset() {
        let camera = Camera::new(1920, 1080, options(Orientation::Portrait, 1.25)).unwrap();
        let filter = camera.filter(&[[0.1; 25], [0.9; 25], [0.1; 25]].concat());
        let (commands, rect) = filter.split_once("',").unwrap();
        assert_eq!(
            rect,
            format!("crop=w=486:h=864:x=0:y={},setsar=1", camera.top)
        );
        let xs: Vec<usize> = commands
            .trim_end_matches(';')
            .split(';')
            .map(|cmd| cmd.split_once(" crop x ").unwrap().1.parse().unwrap())
            .collect();
        assert!(xs.iter().all(|x| x % 2 == 0 && *x <= camera.travel));
        assert!(xs.windows(2).any(|p| p[1] > p[0]));
        assert!(xs.windows(2).any(|p| p[1] < p[0]));
    }
}
