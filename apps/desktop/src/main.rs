#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod updates;
use eframe::egui::{self, Color32, RichText, Vec2};
use std::{
    collections::BTreeSet,
    env,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const LIME: Color32 = Color32::from_rgb(204, 248, 90);
const INK: Color32 = Color32::from_rgb(10, 54, 51);

fn logo() -> egui::IconData {
    let mut rgba = Vec::with_capacity(128 * 128 * 4);
    for y in -64..64 {
        for x in -64..64 {
            let (x, y) = (x as f32, y as f32);
            let (a, b) = (0.85 * x + 0.52 * y, 0.85 * y - 0.52 * x);
            let seam = (((a.abs() - 53.).hypot(b)) - 42.).abs() < 2.6;
            let color = if (x.abs() - 44.).max(0.).hypot((y.abs() - 44.).max(0.)) > 19. {
                Color32::TRANSPARENT
            } else if x.hypot(y) < 40. && !seam {
                LIME
            } else {
                INK
            };
            rgba.extend_from_slice(&color.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: 128,
        height: 128,
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Combined,
    Split,
    Report,
}
struct Job {
    child: Child,
    messages: Receiver<String>,
    errors: Option<thread::JoinHandle<String>>,
    count: usize,
}
impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
struct App {
    icon: Option<egui::TextureHandle>,
    sources: Vec<PathBuf>,
    output: Option<PathBuf>,
    mode: Mode,
    fast: bool,
    precise: bool,
    threshold: i32,
    court: String,
    job: Option<Job>,
    status: String,
    results: BTreeSet<PathBuf>,
    theme: egui::ThemePreference,
    updates: updates::Updates,
    about: bool,
}
impl Default for App {
    fn default() -> Self {
        Self {
            icon: None,
            theme: egui::ThemePreference::System,
            sources: vec![],
            output: None,
            mode: Mode::Combined,
            fast: false,
            precise: false,
            threshold: 9,
            court: String::new(),
            job: None,
            status: "Ready".into(),
            results: BTreeSet::new(),
            updates: Default::default(),
            about: false,
        }
    }
}

fn engine_path() -> std::io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(format!("rallycut{}", env::consts::EXE_SUFFIX)))
}
fn video(p: &Path) -> bool {
    matches!(
        p.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str(),
        "mov" | "mp4"
    )
}
fn open_folder(path: &Path) -> std::io::Result<()> {
    let cmd = if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    Command::new(cmd).arg(path).spawn().map(|_| ())
}
impl App {
    fn select(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .any(|p| !p.is_dir() && !(p.is_file() && video(p)))
        {
            self.status = "Select MOV or MP4 recordings, or folders.".into();
            return;
        }
        paths.sort();
        paths.dedup();
        let dirs: BTreeSet<_> = paths.iter().filter(|p| p.is_dir()).cloned().collect();
        paths.retain(|p| p.is_dir() || !p.parent().is_some_and(|dir| dirs.contains(dir)));
        self.sources = paths;
        self.results.clear();
        self.status = "Ready".into();
    }
    fn start(&mut self) -> std::io::Result<()> {
        self.results.clear();
        let mut cmd = Command::new(engine_path()?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        for p in &self.sources {
            cmd.arg("-i").arg(p);
        }
        if let Some(out) = &self.output {
            cmd.arg("-o").arg(out);
        }
        if self.fast {
            cmd.arg("--fast");
        } else if !self.court.trim().is_empty() {
            cmd.arg("--court").arg(self.court.trim());
        }
        if self.mode == Mode::Report {
            cmd.arg("--timestamp-only");
        } else {
            if self.mode == Mode::Split {
                cmd.arg("--split");
            }
            if self.precise {
                cmd.arg("--precise");
            }
        }
        let mut child = cmd
            .arg("--threshold")
            .arg(self.threshold.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let output = child.stdout.take().unwrap();
        let mut err = child.stderr.take().unwrap();
        let (tx, messages) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let errors = thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            text
        });
        self.job = Some(Job {
            child,
            messages,
            errors: Some(errors),
            count: 0,
        });
        self.status = "Opening recordings…".into();
        Ok(())
    }
    fn poll(&mut self) {
        let Some(job) = self.job.as_mut() else { return };
        let finished = job.child.try_wait();
        loop {
            match job.messages.try_recv() {
                Ok(line) => {
                    if let Some(path) = line.strip_prefix("Report: ") {
                        if let Some(folder) = Path::new(path).parent() {
                            self.results.insert(folder.to_owned());
                        }
                    }
                    if let Some(prefix) = line.strip_suffix(" clips") {
                        job.count += prefix
                            .split_whitespace()
                            .last()
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(0);
                    }
                    self.status = line;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        match finished {
            Ok(None) => return,
            Ok(Some(code)) if code.success() => {
                self.status = format!("{} clips identified. Report saved.", job.count)
            }
            Ok(Some(code)) => {
                if !job.errors.as_ref().unwrap().is_finished() {
                    return;
                }
                let errors = job.errors.take().unwrap().join().unwrap_or_default();
                self.status = if errors.is_empty() {
                    format!("Engine stopped ({code})")
                } else {
                    errors
                };
            }
            Err(e) => self.status = e.to_string(),
        }
        self.job = None;
    }
}
impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.updates.save(storage);
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        let busy = self.job.is_some();
        if busy {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else {
            self.select(ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            }));
        }
        let accent = if ctx.style().visuals.dark_mode {
            LIME
        } else {
            INK
        };
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10., 10.);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let icon = self.icon.get_or_insert_with(|| {
                        ctx.load_texture(
                            "tennis",
                            egui::ColorImage::from_rgba_unmultiplied([128, 128], &logo().rgba),
                            Default::default(),
                        )
                    });
                    ui.image((icon.id(), Vec2::splat(40.)));
                    ui.heading("RallyCut");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("About").clicked() {
                            self.about = true;
                        }
                        ui.selectable_value(&mut self.theme, egui::ThemePreference::Dark, "Dark");
                        ui.selectable_value(&mut self.theme, egui::ThemePreference::Light, "Light");
                        ui.selectable_value(
                            &mut self.theme,
                            egui::ThemePreference::System,
                            "System",
                        );
                        ctx.set_theme(self.theme);
                    });
                });
                ui.separator();
                self.updates.notify(ui, &mut self.about);
                ui.add_enabled_ui(!busy, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(10.);
                        ui.label(
                            RichText::new(if self.sources.is_empty() {
                                "Drop videos or folders here".into()
                            } else {
                                format!("{} selected", self.sources.len())
                            })
                            .strong()
                            .size(19.)
                            .color(accent),
                        );
                        ui.label("MOV and MP4  ·  Processed locally");
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Choose videos…").clicked() {
                                if let Some(paths) = rfd::FileDialog::new()
                                    .add_filter("Recordings", &["mov", "mp4", "MOV", "MP4"])
                                    .pick_files()
                                {
                                    self.select(paths)
                                }
                            }
                            if ui.button("Choose folders…").clicked() {
                                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                                    self.select(paths)
                                }
                            }
                        });
                        if !self.sources.is_empty() {
                            egui::ScrollArea::vertical()
                                .id_salt("inputs")
                                .max_height(60.)
                                .show(ui, |ui| {
                                    for p in &self.sources {
                                        ui.small(p.display().to_string());
                                    }
                                });
                        }
                    });
                    ui.separator();
                    ui.strong("Export");
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.mode, Mode::Combined, "Combined video");
                        ui.selectable_value(&mut self.mode, Mode::Split, "Separate clips");
                        ui.selectable_value(&mut self.mode, Mode::Report, "Timestamps only");
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Output folder…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.output = Some(p);
                                self.results.clear();
                            }
                        }
                        if self.output.is_some() && ui.button("Reset").clicked() {
                            self.output = None;
                            self.results.clear();
                        }
                        ui.label(
                            self.output
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "output/ beside each recording".into()),
                        );
                    });
                    ui.collapsing("Detection and quality", |ui| {
                        ui.checkbox(&mut self.fast, "Fast mode (audio only)");
                        ui.add_enabled(
                            self.mode != Mode::Report,
                            egui::Checkbox::new(&mut self.precise, "Precise cuts (re-encode)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.threshold, 3..=25)
                                .text("Detection threshold"),
                        );
                        ui.add_enabled(
                            !self.fast,
                            egui::TextEdit::singleline(&mut self.court)
                                .hint_text("Court %: left, top, width, height"),
                        );
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                        if ui.button("Stop").clicked() {
                            self.job = None;
                            self.status = "Stopped. Partial files may remain.".into();
                        }
                    } else if ui
                        .add_enabled(
                            !self.sources.is_empty(),
                            egui::Button::new(RichText::new("Process").color(INK).strong())
                                .fill(LIME)
                                .min_size(Vec2::new(120., 36.)),
                        )
                        .clicked()
                    {
                        if let Err(e) = self.start() {
                            self.status = format!("Could not start the bundled engine: {e}");
                        }
                    }
                });
                ui.label(&self.status);
                if !busy {
                    for p in &self.results {
                        if ui.button(format!("Open {}", p.display())).clicked() {
                            if let Err(e) = open_folder(p) {
                                self.status = e.to_string();
                            }
                        }
                    }
                }
            });
        });
        egui::Window::new("About RallyCut")
            .open(&mut self.about)
            .resizable(false)
            .show(ctx, |ui| {
                ui.heading(concat!("RallyCut ", env!("CARGO_PKG_VERSION")));
                ui.label("Created by Wahyu Berlianto");
                ui.hyperlink("https://github.com/wahyubrr/rallycut");
                self.updates.show(ui);
            });
    }
}
fn main() -> eframe::Result<()> {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RallyCut")
            .with_icon(logo())
            .with_inner_size([600., 540.])
            .with_min_inner_size([460., 440.]),
        ..Default::default()
    };
    eframe::run_native(
        "RallyCut",
        native,
        Box::new(|cc| {
            Ok(Box::new(App {
                updates: updates::Updates::load(cc.storage),
                ..Default::default()
            }))
        }),
    )
}
