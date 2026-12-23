mod crop;
pub use crop::{Crop, Orientation};
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Detection {
    #[default]
    Standard,
    Fast,
    Highlight(rallycut_core::highlight::Settings),
}
use rallycut_core::{
    group_with,
    motion::{self, Court, FRAME_BYTES},
    Analyzer, Hit, Rally,
};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Media {
    accelerate: bool,
    dir: PathBuf,
    _workspace: Option<TempDir>,
}
fn tool(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}
fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd.output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
    }
    Ok(result.stdout)
}
// Drain progress continuously, keeping diagnostics separate even on long encodes.
fn render(cmd: &mut Command, mut tick: impl FnMut(f64)) -> Result<()> {
    let mut errors = tempfile::tempfile()?;
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(errors.try_clone()?)
        .spawn()?;
    let stream = BufReader::new(child.stdout.take().unwrap());
    for line in stream.lines().map_while(std::result::Result::ok) {
        if let Some(us) = line
            .strip_prefix("out_time_us=")
            .and_then(|v| v.parse::<i64>().ok())
        {
            tick(us as f64 / 1_000_000.);
        }
    }
    if !child.wait()?.success() {
        errors.rewind()?;
        let mut bytes = Vec::new();
        errors.read_to_end(&mut bytes)?;
        return Err(format!("Export failed: {}", String::from_utf8_lossy(&bytes)).into());
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Encoder {
    Copy,
    VideoToolbox,
    X264,
    Mpeg4,
}

impl Encoder {
    fn select(reencode: bool, accelerate: bool, encoders: &str) -> Self {
        let has = |name: &str| {
            encoders
                .lines()
                .any(|line| line.split_whitespace().nth(1) == Some(name))
        };
        if !reencode {
            Self::Copy
        } else if accelerate && has("h264_videotoolbox") {
            Self::VideoToolbox
        } else if has("libx264") {
            Self::X264
        } else {
            Self::Mpeg4
        }
    }
    fn args(self) -> &'static [&'static str] {
        match self {
            Self::VideoToolbox => &["-c:v", "h264_videotoolbox", "-allow_sw", "0", "-q:v", "80"],
            Self::X264 => &["-c:v", "libx264", "-crf", "18"],
            Self::Mpeg4 => &["-c:v", "mpeg4", "-q:v", "2"],
            Self::Copy => &["-c", "copy"],
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::VideoToolbox => "VideoToolbox",
            Self::X264 | Self::Mpeg4 => "CPU",
            Self::Copy => "Stream copy",
        }
    }
}

impl Media {
    #[cfg(feature = "bundle")]
    pub fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let files: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/bundle.rs"));
        for (name, data) in files {
            let path = temp.path().join(name);
            fs::write(&path, data)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            }
        }
        let dir = temp.path().to_owned();
        if !dir.join(tool("ffmpeg")).is_file() || !dir.join(tool("ffprobe")).is_file() {
            return Err("Missing bundled media tools".into());
        }
        Ok(Self {
            dir,
            accelerate: true,
            _workspace: Some(temp),
        })
    }
    #[cfg(not(feature = "bundle"))]
    pub fn new() -> Result<Self> {
        let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.ffmpeg");
        let dir = if local.join(tool("ffmpeg")).is_file() {
            local
        } else {
            PathBuf::new()
        };
        Ok(Self {
            dir,
            accelerate: true,
            _workspace: None,
        })
    }
    pub fn with_acceleration(mut self, enabled: bool) -> Self {
        self.accelerate = enabled;
        self
    }

    // Let FFmpeg fall back when the input codec or device cannot be
    // accelerated. Request ordinary decoded frames for the CPU filters.
    fn decoder(&self) -> Command {
        let mut cmd = self.command("ffmpeg");
        if self.accelerate && cfg!(target_os = "macos") {
            cmd.args(["-hwaccel", "auto"]);
        }
        cmd
    }

    fn command(&self, name: &str) -> Command {
        let mut c = Command::new(self.dir.join(tool(name)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000);
        }
        c.args(["-v", "error"]);
        if name == "ffmpeg" {
            c.args(["-nostdin", "-n"]);
        }
        c
    }
    fn analyze_audio(&self, path: &Path) -> Result<Analyzer> {
        let mut cmd = self.command("ffmpeg");
        let mut child = cmd
            .arg("-i")
            .arg(path)
            .args([
                "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "-",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdout.take().unwrap();
        let mut detector = Analyzer::default();
        let mut bytes = [0u8; 3840];
        loop {
            match pipe.read_exact(&mut bytes) {
                Ok(()) => detector.push(&std::array::from_fn::<_, 960, _>(|i| {
                    f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
                })),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e.into());
                }
            }
        }
        if !child.wait()?.success() {
            return Err("Audio decoding failed".into());
        }
        Ok(detector)
    }
    pub fn detect(
        &self,
        path: &Path,
        threshold: f64,
        mode: Detection,
        court: Court,
    ) -> Result<(Vec<Rally>, Option<String>)> {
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
        let detector = self.analyze_audio(path)?;
        if (duration - detector.seconds()).abs() > 1. {
            return Err("Audio decoding failed or audio duration differs from video".into());
        }
        let fast = mode == Detection::Fast || matches!(mode,Detection::Highlight(s) if !s.motion);
        let mut hits = detector.candidates(if fast { threshold } else { threshold - 2. });
        let mut tracker = (!fast).then(rallycut_core::strokes::Tracker::default);
        if !fast && !hits.is_empty() {
            self.motion(path, &mut hits, court, tracker.as_mut())?;
        }
        if let Detection::Highlight(s) = mode {
            s.validate()?;
            let rallies = s.select_with(hits, threshold, duration, tracker.as_ref());
            let mut note=format!("Highlight • {}+ estimated hits • {}s gap • {}s before / {}s after • motion {} • missed-hit tolerance {}",s.minimum,s.gap,s.before,s.after,if s.motion{"on"}else{"off"},if s.bridge{"on"}else{"off"});
            if tracker.is_some() && s.strokes {
                note.push_str(" • two stroke-like movements required • repeated bounce filter on");
            }
            return Ok((rallies, Some(note)));
        }
        Ok((
            group_with(hits, threshold, duration, tracker.as_ref()),
            None,
        ))
    }

    fn motion(
        &self,
        path: &Path,
        hits: &mut Vec<Hit>,
        court: Court,
        mut tracker: Option<&mut rallycut_core::strokes::Tracker>,
    ) -> Result<()> {
        // FFmpeg samples presentation timestamps, including variable-rate video.
        // Keep only the requested frames, reusing overlaps between nearby hits.
        let mut evidence = vec![None; hits.len()];
        let mut wanted = std::collections::BTreeMap::new();
        for (i, hit) in hits.iter().enumerate() {
            for index in motion::samples(hit.time) {
                wanted.entry(index).or_insert_with(Vec::new).push(i);
            }
        }
        let last = *wanted.last_key_value().unwrap().0;
        let mut child = self
            .decoder()
            .arg("-i")
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                "fps=10:start_time=0:round=up,scale=320:180:flags=bilinear,format=rgb24",
                "-frames:v",
                &(last + 1).to_string(),
                "-f",
                "rawvideo",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdout.take().unwrap();
        let mut frame = vec![0; FRAME_BYTES];
        let mut pending = std::collections::BTreeMap::<usize, Vec<Vec<u8>>>::new();
        for index in 0..=last {
            match pipe.read_exact(&mut frame) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e.into());
                }
            }
            if tracker.is_none() && !wanted.contains_key(&index) {
                continue;
            }
            let gray = court.grayscale(&frame)?;
            if let Some(t) = tracker.as_mut() {
                t.push(court, &gray);
            }
            if let Some(indices) = wanted.remove(&index) {
                for i in indices {
                    let frames = pending.entry(i).or_default();
                    frames.push(gray.clone());
                    if frames.len() == motion::SAMPLE_COUNT {
                        evidence[i] = court.evidence(frames);
                        pending.remove(&i);
                    }
                }
            }
        }
        drop(pipe);
        if !child.wait()?.success() {
            return Err("Video decoding failed".into());
        }
        for (i, frames) in pending {
            evidence[i] = court.evidence(&frames);
        }
        let mut scores = evidence.into_iter();
        hits.retain_mut(|hit| {
            if let Some(Some(bonus)) = scores.next() {
                hit.score += bonus;
                true
            } else {
                false
            }
        });
        Ok(())
    }
    pub fn align(&self, path: &Path, clips: Vec<Rally>) -> Result<Vec<Cut>> {
        let csv = String::from_utf8(output(
            self.command("ffprobe")
                .args([
                    "-select_streams",
                    "v:0",
                    "-show_packets",
                    "-show_entries",
                    "packet=pts_time,dts_time,flags",
                    "-of",
                    "csv=p=0",
                ])
                .arg(path),
        )?)?;
        // Open GOPs may present B frames earlier than the keyframe.
        let mut groups: Vec<(f64, f64, f64)> = vec![];
        for row in csv.lines() {
            let mut fields = row.split(',');
            let mut number = || fields.next()?.parse::<f64>().ok();
            let (Some(pts), Some(dts)) = (number(), number()) else {
                continue;
            };
            if fields.next().unwrap_or("").contains('K') {
                groups.push((pts.max(0.), dts, pts))
            } else if let Some(g) = groups.last_mut() {
                g.2 = g.2.min(pts)
            }
        }
        let mut cuts: Vec<Cut> = vec![];
        for mut rally in clips {
            let idx = groups.partition_point(|g| g.0 <= rally.start);
            rally.start = if idx == 0 { 0. } else { groups[idx - 1].0 };
            let cutoff = groups
                .get(groups.partition_point(|g| g.2 <= rally.end))
                .map(|g| {
                    rally.end = g.2;
                    g.1
                });
            if let Some(prev) = cuts.last_mut().filter(|p| p.rally.end >= rally.start) {
                prev.rally.hits.extend(rally.hits);
                prev.rally.end = rally.end;
                prev.cutoff = cutoff;
            } else {
                cuts.push(Cut { rally, cutoff })
            }
        }
        Ok(cuts)
    }
    pub fn export(
        &self,
        path: &Path,
        dest: &Path,
        cuts: &[Cut],
        split: bool,
        precise: bool,
        crop: Option<Crop>,
        mut progress: impl FnMut(u8, &str),
    ) -> Result<()> {
        let total: f64 = cuts.iter().map(|c| c.rally.end - c.rally.start).sum();
        let mut done = 0.;
        // Reserve the final tenth for concatenation. Only a successful exit reports 100%.
        let clip_share = if split { 100. } else { 90. };
        let mut last = 0;
        let mut label = String::new();
        let mut report = |value: f64, stage: &str| {
            let percent = (value.clamp(0., 99.) as u8).max(last);
            if percent > last || label != stage {
                progress(percent, stage);
                last = percent;
                label.clear();
                label.push_str(stage);
            }
        };
        let tmp = tempfile::tempdir_in(dest)?;
        let mut list = String::new();
        let camera = crop.map(|c| self.camera(path, c)).transpose()?;
        let reencode = precise || camera.is_some();
        let encoders = if reencode {
            String::from_utf8_lossy(&output(self.command("ffmpeg").arg("-encoders"))?).into_owned()
        } else {
            String::new()
        };
        let mut encoder = Encoder::select(reencode, self.accelerate, &encoders);
        let mut parts = tempfile::tempdir_in(tmp.path())?;
        let stem = path.file_stem().unwrap().to_string_lossy();
        let mut i = 0;
        while i < cuts.len() {
            let cut = &cuts[i];
            let r = &cut.rally;
            let name = format!(
                "{:03}_{:07}-{:07}.mov",
                i + 1,
                (r.start * 1000.).round() as u64,
                (r.end * 1000.).round() as u64
            );
            let target = parts.path().join(&name);
            let mut cmd = if reencode {
                self.decoder()
            } else {
                self.command("ffmpeg")
            };
            cmd.args(["-progress", "pipe:1"])
                .arg("-ss")
                .arg(format!("{:.6}", r.start))
                .arg("-i")
                .arg(path);
            let duration = r.end - r.start;
            let mut planned = 0.;
            if let Some(camera) = &camera {
                let script = tmp.path().join(format!("pan-{i}.txt"));
                if camera.needs_analysis() {
                    planned = duration
                        * if crop.is_some_and(|c| c.tracknet) {
                            0.7
                        } else {
                            0.35
                        };
                }
                if !script.exists() {
                    let stage = format!("Planning pan for clip {} of {}", i + 1, cuts.len());
                    if planned > 0. {
                        report(clip_share * done / total, &stage);
                    }
                    fs::write(
                        &script,
                        self.pan(path, r, camera, |fraction| {
                            report(clip_share * (done + planned * fraction) / total, &stage);
                        })?,
                    )?;
                }
            }
            cmd.args(["-map", "0:v:0"]);
            if camera.is_some() {
                cmd.arg("-/filter:v")
                    .arg(tmp.path().join(format!("pan-{i}.txt")));
            }
            cmd.arg("-t")
                .arg(format!("{duration:.6}"))
                .args(["-map", "0:a:0?"]);
            cmd.args(encoder.args());
            if reencode {
                if camera.is_some() || encoder == Encoder::VideoToolbox {
                    cmd.args(["-pix_fmt", "yuv420p"]);
                }
                cmd.args(["-c:a", "aac", "-b:a", "192k"]);
            } else {
                let drop = "noise=drop='lt(pts,0)'";
                let filter = cut
                    .cutoff
                    .map(|t| {
                        format!(
                            "noise=drop='lt(pts,0)+gte(dts*tb,{:.6})'",
                            t - r.start - 0.00001
                        )
                    })
                    .unwrap_or_else(|| drop.into());
                cmd.args(["-bsf:v", &filter, "-bsf:a", drop]);
            }
            let stage = format!(
                "Exporting clip {} of {} • {}",
                i + 1,
                cuts.len(),
                encoder.label()
            );
            report(clip_share * (done + planned) / total, &stage);
            let result = render(cmd.arg(&target), |seconds| {
                report(
                    clip_share
                        * (done + planned + seconds.min(duration) * (1. - planned / duration))
                        / total,
                    &stage,
                );
            });
            if let Err(error) = result {
                if encoder != Encoder::VideoToolbox {
                    return Err(error);
                }
                if std::env::var_os("RALLYCUT_AI_STATS").is_some() {
                    eprintln!("VideoToolbox: {error}");
                }
                encoder = Encoder::select(true, false, &encoders);
                report(
                    clip_share * done / total,
                    "VideoToolbox unavailable • Retrying on CPU",
                );
                // Never concatenate hardware H.264 with software MPEG-4 or
                // different H.264 parameters. Reuse existing pan scripts.
                parts = tempfile::tempdir_in(tmp.path())?;
                if !split {
                    i = 0;
                    done = 0.;
                    list.clear();
                }
                continue;
            }
            if split || encoder != Encoder::VideoToolbox {}
            if split {
                tempfile::TempPath::from_path(target)
                    .persist_noclobber(dest.join(format!("{stem}_{name}")))?;
            }
            i += 1;
            done += duration;
            list.push_str(&format!("file '{name}'\n"));
        }
        if !split {
            let manifest = parts.path().join("parts.txt");
            fs::File::create(&manifest)?.write_all(list.as_bytes())?;
            report(90., "Joining clips");
            render(
                self.command("ffmpeg")
                    .args(["-progress", "pipe:1", "-f", "concat", "-safe", "1", "-i"])
                    .arg(manifest)
                    .args(["-c", "copy"])
                    .arg(dest.join(format!("{stem}_combined.mov"))),
                |seconds| report(90. + 10. * seconds / total, "Joining clips"),
            )?;
        }
        progress(100, "Export complete");
        Ok(())
    }
}
pub struct Cut {
    pub rally: Rally,
    cutoff: Option<f64>,
}
impl From<Rally> for Cut {
    fn from(rally: Rally) -> Self {
        Self {
            rally,
            cutoff: None,
        }
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;

    #[test]
    fn encoder_respects_copy_and_cpu_only() {
        let codecs = " V....D libx264 H.264\n V....D h264_videotoolbox H.264";
        assert_eq!(Encoder::select(false, true, codecs), Encoder::Copy);
        assert_eq!(Encoder::select(true, true, codecs), Encoder::VideoToolbox);
        assert_eq!(Encoder::select(true, false, codecs), Encoder::X264);
        assert_eq!(
            Encoder::select(true, true, " V....D mpeg4 MPEG-4"),
            Encoder::Mpeg4
        );
    }

    #[cfg(unix)]
    #[test]
    fn hardware_failure_on_second_clip_restarts_only_combined_exports() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir()?;
        let ffmpeg = root.path().join("ffmpeg");
        // Leave a truncated second clip, as a real encoder failure can do.
        fs::write(
            &ffmpeg,
            r#"#!/bin/sh
set -eu
codec=
prev=
for arg do
    case "$arg" in
        -encoders) echo " V....D h264_videotoolbox H.264"; exit 0 ;;
        concat) codec=concat ;;
    esac
    case "$prev" in
        -c:v) codec="$arg" ;;
        -i) input="$arg" ;;
    esac
    prev="$arg"
done
case "$codec:$arg" in
    concat:*) cat "$(dirname "$input")"/*.mov > "$arg" ;;
    h264_videotoolbox:*/002_*) echo partial > "$arg"; exit 1 ;;
    *) echo "$codec" > "$arg" ;;
esac
"#,
        )?;
        fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o700))?;
        let media = Media {
            accelerate: true,
            dir: root.path().to_owned(),
            _workspace: None,
        };
        let cuts: Vec<_> = (0..3)
            .map(|i| {
                Cut::from(Rally {
                    start: i as f64,
                    end: (i + 1) as f64,
                    hits: vec![],
                })
            })
            .collect();
        for split in [false, true] {
            let dest = tempfile::tempdir()?;
            let mut progress = vec![];
            media.export(
                Path::new("match.mov"),
                dest.path(),
                &cuts,
                split,
                true,
                None,
                |percent, _| progress.push(percent),
            )?;
            assert!(progress.windows(2).all(|p| p[0] <= p[1]));
            assert_eq!(progress.last(), Some(&100));
            let mut files = fs::read_dir(dest.path())?
                .map(|entry| entry.unwrap().path())
                .collect::<Vec<_>>();
            files.sort();
            assert_eq!(files.len(), if split { 3 } else { 1 });
            let mut data = String::new();
            for path in files {
                data.push_str(&fs::read_to_string(path)?);
            }
            let first = if split { "h264_videotoolbox" } else { "mpeg4" };
            assert_eq!(data, format!("{first}\nmpeg4\nmpeg4\n"));
        }
        Ok(())
    }
}
