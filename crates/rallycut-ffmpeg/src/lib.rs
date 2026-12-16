use rallycut_core::{
    group,
    motion::{self, Court, FRAME_BYTES},
    Analyzer, Hit, Rally,
};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Media {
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
            _workspace: None,
        })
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
    pub fn detect(
        &self,
        path: &Path,
        threshold: f64,
        fast: bool,
        court: Court,
    ) -> Result<Vec<Rally>> {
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
        let mut child = self
            .command("ffmpeg")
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
        if !child.wait()?.success() || (duration - detector.seconds()).abs() > 1. {
            return Err("Audio decoding failed or audio duration differs from video".into());
        }
        let mut hits = detector.candidates(threshold);
        if !fast && !hits.is_empty() {
            self.motion(path, &mut hits, court)?;
        }
        Ok(group(hits, threshold, duration))
    }

    fn motion(&self, path: &Path, hits: &mut [Hit], court: Court) -> Result<()> {
        // FFmpeg samples presentation timestamps, including variable-rate video.
        // Keep only the requested frames, reusing overlaps between nearby hits.
        let mut wanted = std::collections::BTreeMap::new();
        for (i, hit) in hits.iter().enumerate() {
            for index in motion::samples(hit.time) {
                wanted.entry(index).or_insert_with(Vec::new).push(i);
            }
        }
        let last = *wanted.last_key_value().unwrap().0;
        let mut child = self
            .command("ffmpeg")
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
            if let Some(indices) = wanted.remove(&index) {
                for i in indices {
                    let frames = pending.entry(i).or_default();
                    frames.push(court.grayscale(&frame)?);
                    if frames.len() == 3 {
                        motion::apply(&mut hits[i], frames);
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
            motion::apply(&mut hits[i], &frames)
        }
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
    ) -> Result<()> {
        let tmp = tempfile::tempdir_in(dest)?;
        let mut list = String::new();
        let x264 = precise
            && String::from_utf8_lossy(&output(self.command("ffmpeg").arg("-encoders"))?)
                .contains("libx264 ");
        let stem = path.file_stem().unwrap().to_string_lossy();
        for (i, cut) in cuts.iter().enumerate() {
            let r = &cut.rally;
            let name = format!(
                "{:03}_{:07}-{:07}.mov",
                i + 1,
                (r.start * 1000.).round() as u64,
                (r.end * 1000.).round() as u64
            );
            let target = if split {
                dest.join(format!("{stem}_{name}"))
            } else {
                tmp.path().join(&name)
            };
            let mut cmd = self.command("ffmpeg");
            cmd.arg("-ss")
                .arg(format!("{:.6}", r.start))
                .arg("-i")
                .arg(path)
                .arg("-t")
                .arg(format!("{:.6}", r.end - r.start))
                .args(["-map", "0:v:0", "-map", "0:a:0"]);
            if precise {
                cmd.arg("-c:v")
                    .args(if x264 {
                        ["libx264", "-crf", "18"]
                    } else {
                        ["mpeg4", "-q:v", "2"]
                    })
                    .args(["-c:a", "aac", "-b:a", "192k"]);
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
                cmd.args(["-c", "copy", "-bsf:v", &filter, "-bsf:a", drop]);
            }
            output(cmd.arg(target))?;
            list.push_str(&format!("file '{name}'\n"));
        }
        if !split {
            let manifest = tmp.path().join("parts.txt");
            fs::File::create(&manifest)?.write_all(list.as_bytes())?;
            output(
                self.command("ffmpeg")
                    .args(["-f", "concat", "-safe", "1", "-i"])
                    .arg(manifest)
                    .args(["-c", "copy"])
                    .arg(dest.join(format!("{stem}_combined.mov"))),
            )?;
        }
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
