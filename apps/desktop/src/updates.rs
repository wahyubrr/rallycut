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
    version: String,
    notes: String,
    url: String,
}

#[derive(Default)]
pub struct Updates {
    beta: bool,
    automatic: bool,
    pending: Option<Receiver<Result<Release, String>>>,
    release: Option<Release>,
    error: Option<String>,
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
    pub fn notify(&mut self, ui: &mut egui::Ui, about: &mut bool) {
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
    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.separator();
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
