mod installer;
mod updates;
use rallycut_core::motion::Court;
use rallycut_ffmpeg::{Crop, Cut, Detection, Media, Orientation};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "RallyCut — detect tennis rallies and export highlights
Usage: rallycut [OPTIONS] [FILE_OR_DIRECTORY ...]

Detection uses Standard by default (sound and court motion).
Choose --fast for audio only or --highlight for multi-hit exchanges.

  -i, --input PATH      Recording or folder. Repeat for multiple inputs.
  -o, --output DIR      Default: output/ beside each source
      --split           Write separate clips into a folder per recording
      --timestamp-only  Write the Markdown report only
      --fast            Use Fast detection and skip player motion checks
      --court X,Y,W,H   Court rectangle in percent of displayed frame (left,top,width,height)
      --highlight       Use Highlight detection with a minimum hit count
      --min-hits N      Highlight minimum 3–30 (default 3)
      --hit-gap S       Maximum normal interval 2–8 seconds (default 4)
      --lead-in S       Preparation 0–10 seconds (default 2.5)
      --follow-through S Ending 0–10 seconds (default 2.5)
      --strict-gap      Disable missed-hit tolerance in Highlight
      --basic-motion    Skip Highlight stroke verification and repeated bounce filtering
      --audio-only      Skip movement verification in Highlight
      --threshold N     Detection threshold (default 9). Higher filters more hits.
      --smart-crop MODE Landscape (16:9) or portrait (9:16). Re-encodes video.
      --zoom N          Fixed zoom from 1.0 to 3.0 (default 1.0)
      --vertical N      Fixed crop position, 0 top to 100 bottom (default court center)
      --cpu-only        Disable Core ML and hardware video acceleration
      --player-ai       Use local pose tracking for Smart Crop (AI-enabled Mac builds)
      --tracknet        Use local TrackNet for Smart Crop (AI-enabled Mac builds)
      --ball-trail      Show a fading trail of detected ball positions with Smart Crop
      --crop-only       Crop the full recording without detecting rallies
      --precise         Re-encode for tighter cuts instead of stream copying
      --check-updates   Check GitHub for compatible releases (JSON). Add --beta for previews.
  -V, --version         Print version
  -h, --help            Print help

Scans top-level MOV/MP4 files in the current or specified folder, skipping
_combined exports. Default cuts expand to keyframes. Outputs for match.mov
are output/match_combined.mov and output/active-points.md.

Examples:
  rallycut -i videos
  rallycut -i match.mov --highlight --hit-gap 2.5 --lead-in 1 --follow-through 1
  rallycut -i match.mov --fast --timestamp-only
  rallycut -i videos -o clips --split";
#[derive(Default)]
struct Options {
    inputs: Vec<PathBuf>,
    out: Option<PathBuf>,
    split: bool,
    timestamps: bool,
    mode: Detection,
    court: Court,
    precise: bool,
    crop: Option<Orientation>,
    zoom: Option<f64>,
    vertical: Option<u8>,
    crop_only: bool,
    trail: bool,
    player_ai: bool,
    cpu_only: bool,
    tracknet: bool,
    preview: Option<f64>,
    playback: bool,
    threshold: f64,
    highlight: rallycut_core::highlight::Settings,
    highlight_options: bool,
}
fn stamp(t: f64) -> String {
    let cs = (t * 100.).round() as u64;
    format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}
fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().into_owned()
}
fn scan(p: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = vec![];
    for entry in fs::read_dir(p)? {
        let f = entry?.path();
        if f.is_file()
            && matches!(
                f.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    .as_str(),
                "mov" | "mp4"
            )
            && !stem(&f).to_lowercase().ends_with("_combined")
        {
            files.push(f)
        }
    }
    files.sort();
    Ok(files)
}
fn report(out: &Path) -> io::Result<fs::File> {
    for n in 1.. {
        let name = if n == 1 {
            "active-points.md".into()
        } else {
            format!("active-points-{n}.md")
        };
        let path = out.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => {
                println!("Report: {}", path.display());
                return Ok(file);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}
fn run() -> Result<()> {
    let flags: Vec<_> = env::args_os().skip(1).collect();
    if flags.first().is_some_and(|f| f == "--install-update") {
        let beta = flags.len() == 3 && flags[2] == "--beta";
        if flags.len() != 2 && !beta {
            return Err("Expected a version and optional --beta".into());
        }
        return updates::install(&flags[1].to_string_lossy(), beta);
    }
    if flags.first().is_some_and(|f| f == "--check-updates") {
        return match flags.as_slice() {
            [_] => updates::check(false),
            [_, beta] if beta == "--beta" => updates::check(true),
            _ => Err("Expected --check-updates [--beta]".into()),
        };
    }
    let mut opt = Options {
        threshold: 9.,
        ..Options::default()
    };
    let mut args = env::args_os().skip(1);
    let bare = args.len() == 0;
    while let Some(arg) = args.next() {
        let key = arg.to_string_lossy();
        let (flag, inline) = key
            .split_once('=')
            .filter(|_| key.starts_with("--"))
            .map_or((&*key, None), |(a, b)| (a, Some(b)));
        let mut value = || {
            inline
                .map(std::ffi::OsString::from)
                .or_else(|| args.next())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("Missing value for {flag}"))
        };
        opt.highlight_options |= matches!(
            flag,
            "--min-hits"
                | "--hit-gap"
                | "--lead-in"
                | "--follow-through"
                | "--strict-gap"
                | "--basic-motion"
                | "--audio-only"
        );
        match flag {
            "-i" | "--input" => opt.inputs.push(value()?.into()),
            "-o" | "--out" | "--output" => opt.out = Some(value()?.into()),
            "--court" => {
                let coords = value()?
                    .to_string_lossy()
                    .split(',')
                    .map(|v| v.trim().parse::<f64>())
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                opt.court =
                    Court::percent(coords.try_into().map_err(|_| "Expected --court X,Y,W,H")?)?;
            }
            "--smart-crop" => {
                opt.crop = Some(match value()?.to_string_lossy().to_lowercase().as_str() {
                    "portrait" => Orientation::Portrait,
                    "landscape" => Orientation::Landscape,
                    _ => return Err("Choose --smart-crop portrait or landscape".into()),
                })
            }
            "--vertical" => opt.vertical = Some(value()?.to_string_lossy().parse()?),
            "--zoom" => opt.zoom = Some(value()?.to_string_lossy().parse()?),
            "--threshold" => opt.threshold = value()?.to_string_lossy().parse()?,
            _ if inline.is_some() => return Err(format!("Unexpected option {key}").into()),
            "--" => {
                opt.inputs.extend(args.map(PathBuf::from));
                break;
            }
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("RallyCut {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--min-hits" => opt.highlight.minimum = value()?.to_string_lossy().parse()?,
            "--hit-gap" => opt.highlight.gap = value()?.to_string_lossy().parse()?,
            "--lead-in" => opt.highlight.before = value()?.to_string_lossy().parse()?,
            "--follow-through" => opt.highlight.after = value()?.to_string_lossy().parse()?,
            "--strict-gap" => opt.highlight.bridge = false,
            "--basic-motion" => opt.highlight.strokes = false,
            "--audio-only" => opt.highlight.motion = false,
            "--highlight" | "--fast" => {
                if opt.mode != Detection::Standard {
                    return Err("Choose a single detection mode".into());
                }
                opt.mode = if flag == "--highlight" {
                    Detection::Highlight(opt.highlight)
                } else {
                    Detection::Fast
                };
            }
            "--preview-play" => opt.playback = true,
            "--preview-percent" => opt.preview = Some(value()?.to_string_lossy().parse()?),
            "--tracknet" => opt.tracknet = true,
            "--cpu-only" => opt.cpu_only = true,
            "--player-ai" => opt.player_ai = true,
            "--ball-trail" => opt.trail = true,
            "--crop-only" => opt.crop_only = true,
            "--precise" => opt.precise = true,
            "--split" => opt.split = true,
            "--timestamp-only" => opt.timestamps = true,
            _ if flag.starts_with('-') => {
                return Err(format!("Unknown option {flag}. See --help").into())
            }
            _ => opt.inputs.push(arg.into()),
        }
    }
    if matches!(opt.mode, Detection::Highlight(_)) {
        opt.highlight.validate()?;
        opt.mode = Detection::Highlight(opt.highlight);
    } else if opt.highlight_options {
        return Err("Highlight settings require --highlight".into());
    }
    if opt.playback && opt.preview.is_none() {
        return Err("--preview-play requires --preview-percent".into());
    }
    if opt.vertical.is_some() && opt.crop.is_none() {
        return Err("--vertical requires --smart-crop".into());
    }
    if opt.vertical.is_some_and(|v| v > 100) {
        return Err("--vertical must be between 0 and 100".into());
    }
    if opt.tracknet && opt.crop.is_none() {
        return Err("--tracknet requires --smart-crop".into());
    }
    if opt.player_ai && opt.crop.is_none() {
        return Err("--player-ai requires --smart-crop".into());
    }
    if opt.trail && opt.crop.is_none() {
        return Err("--ball-trail requires --smart-crop".into());
    }
    if (opt.zoom.is_some() || opt.crop_only) && opt.crop.is_none() {
        return Err("--zoom and --crop-only require --smart-crop".into());
    }
    if opt.crop.is_some() && opt.timestamps {
        return Err("Smart Crop requires video export".into());
    }
    if opt.crop_only && (opt.mode != Detection::Standard || opt.split) {
        return Err("--crop-only processes the full input and cannot be combined with detection or split options".into());
    }
    let zoom = opt.zoom.unwrap_or(1.0);
    if !(1.0..=3.0).contains(&zoom) {
        return Err("--zoom must be between 1 and 3".into());
    }
    let crop = opt.crop.map(|orientation| Crop {
        orientation,
        zoom,
        court: opt.court,
        trail: opt.trail,
        player_ai: opt.player_ai,
        tracknet: opt.tracknet,
        vertical: opt.vertical,
    });
    if !opt.threshold.is_finite() {
        return Err("Threshold must be finite".into());
    }
    if opt.timestamps && (opt.split || opt.precise) {
        return Err("--timestamp-only conflicts with --split and --precise".into());
    }
    // Core ML needs its own writable compilation directory even when the
    // CLI runs outside the app. Set it before starting any worker threads.
    #[cfg(target_os = "macos")]
    let _compiler_dir = if !opt.cpu_only && (opt.player_ai || opt.tracknet) {
        tempfile::tempdir()
            .ok()
            .inspect(|dir| env::set_var("TMPDIR", dir.path()))
    } else {
        None
    };
    let cwd = env::current_dir()?;
    if opt.inputs.is_empty() {
        opt.inputs.push(cwd.clone())
    }
    let mut batches: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for source in &opt.inputs {
        let input = cwd.join(source);
        let files = if input.is_dir() {
            scan(&input)?
        } else if input.is_file() {
            vec![input]
        } else {
            return Err(format!("Input not found: {}", source.display()).into());
        };
        if files.is_empty() {
            if bare {
                println!("{HELP}");
                return Ok(());
            }
            return Err(format!("No recordings in {}", source.display()).into());
        }
        // Desktop preview is read-only and must never create export folders.
        if let Some(percent) = opt.preview {
            let media = Media::new()?.with_acceleration(!opt.cpu_only);
            let crop = crop.ok_or("Preview requires --smart-crop")?;
            if !(0.0..=99.0).contains(&percent) || percent.fract() != 0. {
                return Err("Preview percent must be a whole number from 0 to 99".into());
            }
            let frame = media.preview(&files[0], crop, percent as u8, opt.playback)?;
            io::stdout().write_all(&frame)?;
            return Ok(());
        }
        for f in files {
            let out = opt
                .out
                .as_ref()
                .map(|d| cwd.join(d))
                .unwrap_or_else(|| f.parent().unwrap().join("output"));
            batches.entry(out).or_default().push(f);
        }
    }
    for (out, files) in &batches {
        let mut seen = HashSet::new();
        for f in files {
            let name = stem(f);
            if !seen.insert(name.to_lowercase()) {
                return Err(format!("Duplicate recording name: {name}").into());
            }
            let target = if opt.split {
                out.join(&name)
            } else {
                out.join(format!("{name}_combined.mov"))
            };
            if !opt.timestamps && target.exists() {
                return Err(format!(
                    "Already exists: {}. Choose a new -o folder.",
                    target.display()
                )
                .into());
            }
        }
    }
    let media = Media::new()?.with_acceleration(!opt.cpu_only);
    let recordings: usize = batches.values().map(|files| files.len()).sum();
    let mut recording = 0;
    for (out, files) in batches {
        fs::create_dir_all(&out)?;
        let mut md = report(&out)?;
        writeln!(md,"# Estimated tennis highlights\n\nTimes include preparation and follow-through. Contacts are estimates.\n")?;
        for f in files {
            let name = f.file_name().unwrap().to_string_lossy();
            recording += 1;
            println!("Analyzing {name}...");
            let (rallies, note) = if opt.crop_only {
                (
                    vec![media.whole_recording(&f)?.rally],
                    Some("Full recording • Smart Crop".to_string()),
                )
            } else {
                media.detect(&f, opt.threshold, opt.mode, opt.court)?
            };
            let cuts: Vec<Cut> =
                if crop.is_some() || opt.precise || opt.timestamps || rallies.is_empty() {
                    rallies.into_iter().map(Cut::from).collect()
                } else {
                    media.align(&f, rallies)?
                };
            let label = match opt.mode {
                Detection::Standard if opt.crop_only => "Smart Crop",
                Detection::Standard => "Standard",
                Detection::Fast => "Fast",
                Detection::Highlight(_) => "Highlight",
            };
            writeln!(md, "## {name}\n")?;
            if let Some(summary) = &note {
                println!("{}", summary.lines().next().unwrap_or_default());
                writeln!(md, "{summary}\n")?;
            }
            println!("{name} {} clips", cuts.len());
            let highlight = matches!(opt.mode, Detection::Highlight(_));
            if highlight {
                writeln!(md,"| Clip | Start | End | Duration | Estimated hits | Possible contacts |\n|---|---|---|---|---|---|")?;
            } else {
                writeln!(
                    md,
                    "| Clip | Start | End | Possible contacts |\n|---|---|---|---|"
                )?;
            }
            for (i, cut) in cuts.iter().enumerate() {
                let r = &cut.rally;
                let hits = r
                    .hits
                    .iter()
                    .map(|h| stamp(h.time))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    md,
                    "| {} | {} | {} | {}{hits} |",
                    i + 1,
                    stamp(r.start),
                    stamp(r.end),
                    if highlight {
                        format!("{:.2}s | {} | ", r.end - r.start, r.hits.len())
                    } else {
                        String::new()
                    }
                )?;
            }
            writeln!(md)?;
            if !opt.timestamps && !cuts.is_empty() {
                let mut dest = out.to_owned();
                if opt.split {
                    dest.push(stem(&f));
                    fs::create_dir(&dest)?
                }
                let progress = |percent, stage: &str| {
                    println!(
                        "Export: {percent}% Recording {recording}/{recordings} • {label} • {stage}"
                    );
                };
                media.export(&f, &dest, &cuts, opt.split, opt.precise, crop, progress)?;
            }
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("rallycut: {e}");
        std::process::exit(1)
    }
}
