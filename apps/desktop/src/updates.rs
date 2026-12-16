use eframe::egui;
use std::{
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

#[derive(serde::Deserialize)]
struct Release {
    available: bool,
    installable: bool,
    version: String,
    notes: String,
    url: String,
}

#[derive(Default)]
pub struct Updates {
    beta: bool,
    automatic: bool,
    installation: Option<Receiver<Result<(), String>>>,
    pending: Option<Receiver<Result<Release, String>>>,
    release: Option<Release>,
    error: Option<String>,
}

fn install(version: String, beta: bool) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let engine = super::engine_path().map_err(|e| e.to_string())?;
    // Windows keeps the running executable locked. Run a separate helper.
    #[cfg(windows)]
    let engine = {
        let copy = engine.with_file_name(".rallycut-updater.exe");
        if copy.exists() {
            std::fs::remove_file(&copy).map_err(|e| e.to_string())?
        }
        let mut file = std::fs::File::create_new(&copy).map_err(|e| e.to_string())?;
        std::io::copy(
            &mut std::fs::File::open(engine).map_err(|e| e.to_string())?,
            &mut file,
        )
        .map_err(|e| e.to_string())?;
        copy
    };
    let mut cmd = Command::new(engine);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args(["--install-update", &version]);
    if beta {
        cmd.arg("--beta");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut reply)
        .map_err(|e| e.to_string())?;
    if reply.trim() != "READY" {
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        return Err(format!(
            "Installation failed. {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"INSTALL\n")
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn query(beta: bool) -> Result<Release, String> {
    let mut cmd = Command::new(super::engine_path().map_err(|e| e.to_string())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.arg("--check-updates");
    if beta {
        cmd.arg("--beta");
    }
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid release information.".to_owned())
}

impl Updates {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut state = Self::default();
        if let Some(s) = storage {
            state.beta = s.get_string("beta").as_deref() == Some("true");
            state.automatic = s.get_string("automatic").as_deref() == Some("true");
        }
        if state.automatic {
            state.check();
        }
        state
    }
    pub fn save(&self, s: &mut dyn eframe::Storage) {
        s.set_string("beta", self.beta.to_string());
        s.set_string("automatic", self.automatic.to_string());
    }
    fn check(&mut self) {
        let (tx, rx) = mpsc::channel();
        let beta = self.beta;
        self.release = None;
        self.error = None;
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(query(beta));
        });
    }
    pub fn installing(&self) -> bool {
        self.installation.is_some()
    }
    pub fn notify(&mut self, ui: &mut egui::Ui, about: &mut bool) {
        if let Some(rx) = &self.installation {
            match rx.try_recv() {
                Ok(Ok(())) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.installation = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(150))
                }
                Err(_) => {
                    self.error = Some("Installer stopped.".into());
                    self.installation = None;
                }
            }
            ui.label("Downloading and verifying update…");
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(info)) => {
                    self.release = Some(info);
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Update check interrupted.".into());
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(150))
                }
            }
        }
        if let Some(info) = self.release.as_ref().filter(|r| r.available) {
            if ui
                .button(format!(
                    "RallyCut {} is available — View update",
                    info.version
                ))
                .clicked()
            {
                *about = true;
            }
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.separator();
        if self.installing() {
            ui.label("Downloading and verifying update…");
            return;
        }
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Channel");
                let old = self.beta;
                ui.selectable_value(&mut self.beta, false, "Stable");
                ui.selectable_value(&mut self.beta, true, "Stable + beta");
                if old != self.beta {
                    self.release = None;
                    self.error = None;
                }
            });
            ui.checkbox(&mut self.automatic, "Check GitHub on startup");
            if ui.button("Check for Updates").clicked() {
                self.check();
            }
        });
        if self.pending.is_some() {
            ui.label("Checking GitHub…");
        }
        if let Some(e) = &self.error {
            ui.label(e);
        }
        if let Some(info) = &self.release {
            if info.version.is_empty() {
                ui.label("No compatible release on this channel.");
            } else if info.available {
                ui.strong(format!("Version {} available", info.version));
            } else {
                ui.label("RallyCut is up to date.");
            }
            if !info.notes.is_empty() {
                egui::ScrollArea::vertical()
                    .max_height(150.)
                    .show(ui, |ui| {
                        ui.label(&info.notes);
                    });
            }
            if info.installable {
                if ui
                    .add_enabled(!busy, egui::Button::new("Download, Install and Restart"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    self.installation = Some(rx);
                    self.error = None;
                    let version = info.version.clone();
                    let beta = self.beta;
                    thread::spawn(move || {
                        let _ = tx.send(install(version, beta));
                    });
                }
                if busy {
                    ui.label("Wait for processing to finish.");
                }
            }
            ui.hyperlink_to(
                if info.available {
                    "Download on GitHub"
                } else {
                    "View releases on GitHub"
                },
                &info.url,
            );
        }
    }
}
