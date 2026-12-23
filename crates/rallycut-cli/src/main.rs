mod installer;
mod updates;
use rallycut_core::motion::Court;
use rallycut_ffmpeg::{Cut, Media};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "RallyCut — detect tennis rallies and export highlights
Usage: rallycut [OPTIONS] [FILE_OR_DIRECTORY ...]

  -i, --input PATH      Recording or folder. Repeat for multiple inputs.
  -o, --output DIR      Default: output/ beside each source
      --split           Write separate clips into a folder per recording
      --timestamp-only  Write the Markdown report only
      --fast            Audio only, skip player motion checks
      --court X,Y,W,H   Court rectangle in percent of displayed frame (left,top,width,height)
      --threshold N     Detection threshold (default 9). Higher filters more hits.
      --precise         Re-encode for tighter cuts instead of stream copying
      --check-updates   Check GitHub for compatible releases (JSON). Add --beta for previews.
  -V, --version         Print version
  -h, --help            Print help

Scans top-level MOV/MP4 files in the current or specified folder, skipping
_combined exports. Default cuts expand to keyframes. Outputs for match.mov
are output/match_combined.mov and output/active-points.md.

Examples:
  rallycut -i videos
  rallycut -i match.mov --fast --timestamp-only
  rallycut -i videos -o clips --split";
#[derive(Default)]
struct Options {
    inputs: Vec<PathBuf>,
    out: Option<PathBuf>,
    split: bool,
    timestamps: bool,
    fast: bool,
    court: Court,
    precise: bool,
    threshold: f64,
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
            "--fast" => opt.fast = true,
            "--precise" => opt.precise = true,
            "--split" => opt.split = true,
            "--timestamp-only" => opt.timestamps = true,
            _ if flag.starts_with('-') => {
                return Err(format!("Unknown option {flag}. See --help").into())
            }
            _ => opt.inputs.push(arg.into()),
        }
    }
    if !opt.threshold.is_finite() {
        return Err("Threshold must be finite".into());
    }
    if opt.timestamps && (opt.split || opt.precise) {
        return Err("--timestamp-only conflicts with --split and --precise".into());
    }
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
                out.join(name)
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
    let media = Media::new()?;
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
            let rallies = media.detect(&f, opt.threshold, opt.fast, opt.court)?;
            let cuts: Vec<Cut> = if opt.precise || opt.timestamps || rallies.is_empty() {
                rallies.into_iter().map(Cut::from).collect()
            } else {
                media.align(&f, rallies)?
            };
            println!("{name} {} clips", cuts.len());
            writeln!(
                md,
                "## {name}\n\n| Clip | Start | End | Possible contacts |\n|---|---|---|---|"
            )?;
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
                    "| {} | {} | {} | {hits} |",
                    i + 1,
                    stamp(r.start),
                    stamp(r.end)
                )?;
            }
            writeln!(md)?;
            if !opt.timestamps && !cuts.is_empty() {
                let mut dest = out.clone();
                if opt.split {
                    dest.push(stem(&f));
                    fs::create_dir(&dest)?
                }
                media.export(
                    &f,
                    &dest,
                    &cuts,
                    opt.split,
                    opt.precise,
                    |percent, stage| {
                        println!("Export: {percent}% Recording {recording}/{recordings} • {stage}");
                    },
                )?;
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
