//! Called only after checking the Ed25519 signature. Keep replacements and
//! backups on the same volume, and never replace the user's entire folder.
use super::Result;
use semver::Version;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(target_os = "macos")]
fn layout(exe: &Path) -> Result<(PathBuf, Vec<String>, String)> {
    let app = exe.ancestors().nth(3).ok_or("Invalid app location")?;
    if app.file_name().and_then(|s| s.to_str()) != Some("RallyCut.app")
        || !exe.ends_with("Contents/Helpers/rallycut")
    {
        return Err("Install from About in RallyCut.app".into());
    }
    Ok((
        app.parent().ok_or("Invalid app folder")?.into(),
        vec!["RallyCut.app".into()],
        "RallyCut.app/Contents/MacOS/RallyCut".into(),
    ))
}

#[cfg(not(target_os = "macos"))]
fn layout(exe: &Path) -> Result<(PathBuf, Vec<String>, String)> {
    let root = exe.parent().ok_or("Missing executable directory")?;
    #[cfg(windows)]
    {
        if exe.file_name().and_then(|s| s.to_str()) != Some(".rallycut-updater.exe") {
            return Err("Start updates from About".into());
        }
    }
    let suffix = env::consts::EXE_SUFFIX;
    let gui = format!("RallyCut-Desktop{suffix}");
    Ok((
        root.into(),
        vec![gui.clone(), format!("rallycut{suffix}")],
        gui,
    ))
}

fn unpack(file: &Path, stage: &Path) -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        if !Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(file)
            .arg(stage)
            .status()?
            .success()
        {
            return Err("Cannot unpack the update".into());
        }
        if !Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(stage.join("RallyCut.app"))
            .status()?
            .success()
        {
            return Err("App bundle signature check failed".into());
        }
        Ok(stage.into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        let tar = PathBuf::from(env::var_os("SystemRoot").ok_or("Missing Windows directory")?)
            .join("System32/tar.exe");
        #[cfg(not(windows))]
        let tar = PathBuf::from("/usr/bin/tar");
        if !Command::new(tar)
            .arg("-xf")
            .arg(file)
            .arg("-C")
            .arg(stage)
            .status()?
            .success()
        {
            return Err("Cannot unpack update. Check that tar is available.".into());
        }
        Ok(stage.join(format!("RallyCut-{}-x64", env::consts::OS)))
    }
}

fn launch(program: &Path) -> Result<()> {
    let mut child = Command::new(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..30 {
        thread::sleep(Duration::from_millis(100));
        if child.try_wait()?.is_some() {
            return Err("Replacement exited at startup".into());
        }
    }
    Ok(())
}

pub fn apply(file: &Path, version: &Version) -> Result<()> {
    let (root, names, gui) = layout(&env::current_exe()?)?;
    if !root.join(&gui).is_file() {
        return Err("Original app not found. Use manual download.".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".rallycut-update-")
        .tempdir_in(&root)
        .map_err(|_| "App folder is not writable. Use manual download.")?;
    let stage = temp.path().join("new");
    fs::create_dir(&stage)?;
    let new = unpack(file, &stage)?;
    let backup = temp.path().join("previous");
    fs::create_dir(&backup)?;
    for name in &names {
        for dir in [&new, &root] {
            let meta = fs::symlink_metadata(dir.join(name))?;
            if meta.is_symlink()
                || (if cfg!(target_os = "macos") {
                    !meta.is_dir()
                } else {
                    !meta.is_file()
                })
            {
                return Err("Unexpected package layout. Use manual download.".into());
            }
        }
    }
    let engine = if cfg!(target_os = "macos") {
        new.join("RallyCut.app/Contents/Helpers/rallycut")
    } else {
        new.join(&names[1])
    };
    let out = Command::new(engine).arg("--version").output()?;
    if !out.status.success()
        || String::from_utf8_lossy(&out.stdout).trim() != format!("RallyCut {version}")
        || !new.join(&gui).is_file()
    {
        return Err("Downloaded app does not match the release version".into());
    }
    // The GUI exits only after staging is complete. No changes on a closed pipe.
    println!("READY");
    io::stdout().flush()?;
    let mut ack = String::new();
    io::stdin().read_line(&mut ack)?;
    if ack.trim() != "INSTALL" {
        return Err("Installation cancelled".into());
    }
    thread::sleep(Duration::from_secs(2));
    let result = (|| -> Result<()> {
        for name in &names {
            let original = root.join(name);
            fs::rename(&original, backup.join(name))?;
            fs::rename(new.join(name), original)?;
        }
        launch(&root.join(&gui))
    })();
    if let Err(e) = result {
        for name in names.iter().rev() {
            let saved = backup.join(name);
            if !saved.exists() {
                continue;
            }
            let current = root.join(name);
            if (current.exists() && fs::rename(&current, new.join(name)).is_err())
                || fs::rename(saved, current).is_err()
            {
                let recovery = temp.keep();
                return Err(
                    format!("Restore the previous build from {}", recovery.display()).into(),
                );
            }
        }
        let _ = fs::write(root.join("RallyCut-update-error.log"), e.to_string());
        launch(&root.join(&gui))?;
        return Err(e);
    }
    Ok(())
}
