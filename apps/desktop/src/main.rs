#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod preview;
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

#[derive(PartialEq, Clone, Copy)]
enum Detection {
    Standard,
    Fast,
    Highlight,
}
struct Job {
    child: Child,
    messages: Receiver<String>,
    errors: Option<thread::JoinHandle<String>>,
    count: usize,
    progress: Option<u8>,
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
    detection: Detection,
    minimum_hits: usize,
    hit_gap: f32,
    lead_in: f32,
    follow_through: f32,
    allow_missed: bool,
    verify_motion: bool,
    verify_strokes: bool,
    precise: bool,
    crop: bool,
    ball_trail: bool,
    preview: preview::Preview,
    portrait: bool,
    zoom: f32,
    vertical: Option<u8>,
    full_video: bool,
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
            detection: Detection::Standard,
            minimum_hits: 3,
            hit_gap: 4.,
            lead_in: 2.5,
            follow_through: 2.5,
            allow_missed: true,
            verify_motion: true,
            verify_strokes: true,
            precise: false,
            crop: false,
            ball_trail: false,
            preview: Default::default(),
            portrait: true,
            zoom: 1.0,
            vertical: None,
            full_video: false,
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
        self.preview = Default::default();
        self.results.clear();
        self.status = "Ready".into();
    }
    fn destination_label(&self) -> String {
        if let Some(path) = &self.output {
            return path.display().to_string();
        }
        let mut dirs = self.sources.iter().map(|p| {
            if p.is_dir() {
                p.as_path()
            } else {
                p.parent().unwrap_or(p)
            }
        });
        let Some(first) = dirs.next() else {
            return "Output folder beside the recording".into();
        };
        if dirs.any(|d| d != first) {
            "Output folder in each input directory".into()
        } else {
            first.join("output").display().to_string()
        }
    }
    fn processing_note(&self) -> Option<&'static str> {
        if self.mode != Mode::Report {
            if self.crop {
                return Some("Smart Crop tracks the action and re-encodes the video. This can take several minutes.");
            }
            if self.precise {
                return Some(
                    "Precise cuts re-encode video and audio. This can take several minutes.",
                );
            }
        }
        if (self.detection == Detection::Standard
            || (self.detection == Detection::Highlight && self.verify_motion))
            && self.job.as_ref().and_then(|job| job.progress).is_none()
        {
            return Some("Analyzing the full recording for rallies can take several minutes.");
        }
        if self.sources.len() > 1 || self.sources.first().is_some_and(|p| p.is_dir()) {
            return Some(
                "RallyCut processes recordings one at a time. Large batches can take a while.",
            );
        }
        None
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
        let cropping = self.crop && self.mode != Mode::Report;
        let full = cropping && self.full_video && self.mode == Mode::Combined;
        if cropping {
            cmd.args([
                "--smart-crop",
                if self.portrait {
                    "portrait"
                } else {
                    "landscape"
                },
                "--zoom",
            ])
            .arg(format!("{:.2}", self.zoom));
            if let Some(position) = self.vertical {
                cmd.arg("--vertical").arg(position.to_string());
            }
            if self.ball_trail {
                cmd.arg("--ball-trail");
            }
            if full {
                cmd.arg("--crop-only");
            }
        }
        if self.detection == Detection::Fast && !full {
            cmd.arg("--fast");
        } else if !self.court.trim().is_empty() {
            cmd.arg("--court").arg(self.court.trim());
        }
        if self.detection == Detection::Highlight && !full {
            cmd.arg("--highlight")
                .arg("--min-hits")
                .arg(self.minimum_hits.to_string())
                .arg("--hit-gap")
                .arg(self.hit_gap.to_string())
                .arg("--lead-in")
                .arg(self.lead_in.to_string())
                .arg("--follow-through")
                .arg(self.follow_through.to_string());
            if !self.allow_missed {
                cmd.arg("--strict-gap");
            }
            if !self.verify_motion {
                cmd.arg("--audio-only");
            } else if !self.verify_strokes {
                cmd.arg("--basic-motion");
            }
        }
        if self.mode == Mode::Report {
            cmd.arg("--timestamp-only");
        } else {
            if self.mode == Mode::Split {
                cmd.arg("--split");
            }
            if self.precise && !cropping {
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
            progress: None,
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
                    job.progress = line
                        .strip_prefix("Export: ")
                        .and_then(|text| text.split_once("% "))
                        .and_then(|(pct, _)| pct.parse().ok());
                    self.status = if job.progress.is_some() {
                        line.split_once("% ").unwrap().1.to_owned()
                    } else {
                        line
                    };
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
        } else if !self.updates.installing() {
            self.select(ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            }));
        }
        let dark = ctx.style().visuals.dark_mode;
        let accent = if dark {
            LIME
        } else {
            Color32::from_rgb(5, 99, 74)
        };
        let icon = self
            .icon
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "tennis",
                    egui::ColorImage::from_rgba_unmultiplied([128, 128], &logo().rgba),
                    Default::default(),
                )
            })
            .id();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(28))
            .show(ctx, |ui| {
                let rect = ui.max_rect().expand(28.);
                let (start, mid, end) = if dark {
                    (
                        Color32::from_rgb(11, 31, 32),
                        Color32::from_rgb(16, 26, 27),
                        Color32::from_gray(22),
                    )
                } else {
                    (
                        Color32::from_rgb(237, 250, 242),
                        Color32::from_rgb(246, 253, 249),
                        Color32::WHITE,
                    )
                };
                let mut mesh = egui::Mesh::default();
                for (point, color) in [
                    (rect.left_top(), start),
                    (rect.right_top(), mid),
                    (rect.right_bottom(), end),
                    (rect.left_bottom(), mid),
                ] {
                    mesh.colored_vertex(point, color);
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(mesh);
                ui.spacing_mut().item_spacing = Vec2::new(8., 10.);
                ui.spacing_mut().button_padding = Vec2::new(9., 5.);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.image((icon, Vec2::splat(34.)));
                        ui.label(RichText::new("RallyCut").size(29.).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("About").clicked() {
                                self.about = true;
                            }
                            ui.spacing_mut().item_spacing.x = 2.;
                            ui.selectable_value(
                                &mut self.theme,
                                egui::ThemePreference::Dark,
                                "Dark",
                            );
                            ui.selectable_value(
                                &mut self.theme,
                                egui::ThemePreference::Light,
                                "Light",
                            );
                            ui.selectable_value(
                                &mut self.theme,
                                egui::ThemePreference::System,
                                "System",
                            );
                            ctx.set_theme(self.theme);
                        });
                    });
                    self.updates.notify(ui, &mut self.about);
                    ui.add_space(10.);
                    ui.add_enabled_ui(!busy && !self.updates.installing(), |ui| {
                        let hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
                        let size = Vec2::new(ui.available_width(), 152.);
                        ui.allocate_ui_with_layout(
                            size,
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                let area = ui.max_rect();
                                ui.painter().rect_filled(
                                    area,
                                    14.,
                                    accent.gamma_multiply(if hover { 0.15 } else { 0.045 }),
                                );
                                let mut path = Vec::new();
                                for (i, corner) in [
                                    area.right_bottom(),
                                    area.left_bottom(),
                                    area.left_top(),
                                    area.right_top(),
                                ]
                                .iter()
                                .enumerate()
                                {
                                    let angle = i as f32 * std::f32::consts::FRAC_PI_2;
                                    let center = *corner
                                        - Vec2::angled(angle + std::f32::consts::FRAC_PI_4)
                                            * 14_f32.hypot(14.);
                                    for j in 0..=8 {
                                        path.push(
                                            center
                                                + Vec2::angled(
                                                    angle + j as f32 * std::f32::consts::PI / 16.,
                                                ) * 14.,
                                        );
                                    }
                                }
                                path.push(path[0]);
                                ui.painter().extend(egui::Shape::dashed_line(
                                    &path,
                                    egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.5)),
                                    6.,
                                    5.,
                                ));
                                let empty = self.sources.is_empty();
                                ui.add_space(if empty { 20. } else { 8. });
                                ui.label(
                                    RichText::new(if empty { "↓" } else { "▶" })
                                        .size(24.)
                                        .color(accent),
                                );
                                let names = self
                                    .sources
                                    .iter()
                                    .map(|p| {
                                        p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()
                                    })
                                    .collect::<Vec<_>>()
                                    .join("  •  ");
                                let title = match self.sources.len() {
                                    0 => "Drop videos or folders here".into(),
                                    1 => names.clone(),
                                    n => format!("{n} items selected"),
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(title).strong().size(16.))
                                        .truncate(),
                                );
                                if !empty {
                                    ui.add(
                                        egui::Label::new(RichText::new(names).weak()).truncate(),
                                    )
                                    .on_hover_text(
                                        self.sources
                                            .iter()
                                            .map(|p| p.display().to_string())
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    );
                                }
                                ui.allocate_ui_with_layout(
                                    Vec2::new(264., 28.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_sized(
                                                [128., 28.],
                                                egui::Button::new("Choose Videos…"),
                                            )
                                            .clicked()
                                        {
                                            if let Some(paths) = rfd::FileDialog::new()
                                                .add_filter(
                                                    "Recordings",
                                                    &["mov", "mp4", "MOV", "MP4"],
                                                )
                                                .pick_files()
                                            {
                                                self.select(paths);
                                            }
                                        }
                                        if ui
                                            .add_sized(
                                                [128., 28.],
                                                egui::Button::new("Choose Folder…"),
                                            )
                                            .clicked()
                                        {
                                            if let Some(paths) =
                                                rfd::FileDialog::new().pick_folders()
                                            {
                                                self.select(paths);
                                            }
                                        }
                                    },
                                );
                            },
                        );
                        ui.add_space(8.);
                        ui.add_enabled_ui(self.mode != Mode::Report, |ui| {
                            egui::Frame::NONE
                                .inner_margin(14)
                                .corner_radius(14)
                                .stroke(egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.4)))
                                .fill(accent.gamma_multiply(if self.crop { 0.12 } else { 0.06 }))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().icon_width = 22.;
                                        ui.checkbox(
                                            &mut self.crop,
                                            RichText::new("Smart Crop")
                                                .strong()
                                                .size(19.)
                                                .color(accent),
                                        );
                                        ui.weak("Horizontal auto-pan • Fixed zoom and height");
                                    });
                                    if self.crop && self.mode != Mode::Report {
                                        ui.horizontal(|ui| {
                                            ui.selectable_value(
                                                &mut self.portrait,
                                                true,
                                                "Portrait  9:16",
                                            );
                                            ui.selectable_value(
                                                &mut self.portrait,
                                                false,
                                                "Landscape  16:9",
                                            );
                                        });
                                        ui.add(
                                            egui::Slider::new(&mut self.zoom, 1.0..=3.0)
                                                .step_by(0.05)
                                                .fixed_decimals(2)
                                                .suffix("×")
                                                .text("Fixed zoom"),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.strong("Vertical position");
                                            ui.label(self.vertical.map(|v| format!("{v}%")).unwrap_or_else(|| "Court center".into()));
                                            if ui.button("Reset").clicked() {
                                                self.vertical = None;
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Top");
                                            let mut position = self.vertical.unwrap_or(50);
                                            if ui.add(egui::Slider::new(&mut position, 0..=100).show_value(false)).changed() {
                                                self.vertical = Some(position);
                                            }
                                            ui.label("Bottom");
                                        });
                                        ui.weak("Zoom in if the frame already uses the full height.");
                                        ui.checkbox(&mut self.ball_trail, "Ball Trail")
                                            .on_hover_text("Show a fading trail behind the detected ball in preview and export.");
                                        self.crop_preview(ui);
                                        if self.mode == Mode::Combined {
                                            ui.checkbox(
                                                &mut self.full_video,
                                                "Crop full video without cutting rallies",
                                            );
                                        }
                                        ui.weak(
                                            "Cropping re-encodes video. Panning needs extra width.",
                                        );
                                    }
                                });
                        });
                        ui.strong("Export");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            let width = (ui.available_width() - 4.) / 3.;
                            for (mode, label) in [
                                (Mode::Combined, "Combined video"),
                                (Mode::Split, "Separate clips"),
                                (Mode::Report, "Timestamps only"),
                            ] {
                                if ui
                                    .add_sized(
                                        [width, 28.],
                                        egui::SelectableLabel::new(self.mode == mode, label),
                                    )
                                    .clicked()
                                {
                                    self.mode = mode;
                                }
                            }
                        });
                        ui.weak(match self.mode {
                            Mode::Combined => {
                                "One highlight video per recording and a Markdown report."
                            }
                            Mode::Split => "A folder of clips per recording and a Markdown report.",
                            Mode::Report => "A Markdown report with estimated start and end times.",
                        });
                        ui.add_space(8.);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Change…").clicked() {
                                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                    self.output = Some(p);
                                    self.results.clear();
                                    self.status = "Ready".into();
                                }
                            }
                            if self.output.is_some() && ui.button("Reset").clicked() {
                                self.output = None;
                                self.results.clear();
                                self.status = "Ready".into();
                            }
                            let dest = self.destination_label();
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(egui::Label::new(&dest).truncate())
                                        .on_hover_text(&dest);
                                },
                            );
                        });
                        ui.separator();
                        if !(self.crop && self.full_video && self.mode == Mode::Combined) {
                            ui.collapsing("Detection and quality", |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(&mut self.detection, Detection::Standard, "Standard");
                                    ui.selectable_value(&mut self.detection, Detection::Fast, "Fast");
                                    ui.selectable_value(&mut self.detection, Detection::Highlight, "Highlight");
                                });
                                if self.detection == Detection::Highlight {
                                    ui.weak("Keeps qualifying rallies from the first detected hit. Requires audio.");
                                    ui.add(egui::Slider::new(&mut self.minimum_hits, 3..=30).text("Minimum hits per rally"));
                                    ui.add(egui::Slider::new(&mut self.hit_gap, 2.0..=8.0).step_by(0.5).text("Maximum hit gap (s)"));
                                    ui.add(egui::Slider::new(&mut self.lead_in, 0.0..=10.0).step_by(0.5).text("Before first hit (s)"));
                                    ui.add(egui::Slider::new(&mut self.follow_through, 0.0..=10.0).step_by(0.5).text("After last hit (s)"));
                                    ui.checkbox(&mut self.allow_missed,"Allow missed hits");
                                    ui.checkbox(&mut self.verify_motion,"Verify player movement");
                                    if self.verify_motion {
                                        ui.checkbox(&mut self.verify_strokes,"Require two stroke-like movements")
                                            .on_hover_text("Checks for swings and filters repeated bounces near a stationary player before counting hits.");
                                    }
                                }
                                ui.add_enabled(
                                    self.mode != Mode::Report && !self.crop,
                                    egui::Checkbox::new(
                                        &mut self.precise,
                                        "Precise cuts • Re-encode video and audio",
                                    ),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.threshold, 3..=25)
                                        .text("Detection threshold"),
                                );
                                    ui.add_enabled(
                                        self.detection != Detection::Fast,
                                        egui::TextEdit::singleline(&mut self.court)
                                            .hint_text("Court %: left, top, width, height"),
                                    );
                            });
                        }
                    });
                    ui.add_space(8.);
                    if let Some(note) = self.processing_note() {
                        egui::Frame::NONE
                            .fill(accent.gamma_multiply(0.10))
                            .corner_radius(10)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(note);
                            });
                    }
                    let progress = self.job.as_ref().and_then(|job| job.progress);
                    if let Some(percent) = progress {
                        ui.add(
                            egui::ProgressBar::new(percent as f32 / 100.)
                                .text(format!("{percent}%"))
                                .fill(accent),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if busy {
                            if ui.button("Stop").clicked() {
                                self.job = None;
                                self.status = "Stopped. Partial files may remain.".into();
                            }
                            if progress.is_none() {
                                ui.spinner();
                            }
                        } else {
                            let process = egui::Button::new(
                                RichText::new("Process")
                                    .color(if dark { INK } else { Color32::WHITE })
                                    .strong(),
                            )
                            .fill(accent)
                            .min_size(Vec2::new(104., 34.));
                            if ui
                                .add_enabled(
                                    !self.sources.is_empty() && !self.updates.installing(),
                                    process,
                                )
                                .clicked()
                            {
                                if let Err(e) = self.start() {
                                    self.status =
                                        format!("Could not start the bundled engine: {e}");
                                }
                            }
                            if self.results.len() == 1 {
                                if ui.button("Open folder").clicked() {
                                    if let Err(e) = open_folder(self.results.first().unwrap()) {
                                        self.status = e.to_string();
                                    }
                                }
                            } else if self.results.len() > 1 {
                                ui.menu_button("Open folder", |ui| {
                                    for p in &self.results {
                                        if ui.button(p.display().to_string()).clicked() {
                                            if let Err(e) = open_folder(p) {
                                                self.status = e.to_string();
                                            }
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&self.status).weak()).truncate())
                                .on_hover_text(&self.status);
                        });
                    });
                });
            });
        egui::Window::new("About RallyCut")
            .open(&mut self.about)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .resizable(false)
            .vscroll(true)
            .default_width(340.)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.image((icon, Vec2::splat(92.)));
                    ui.label(RichText::new("RallyCut").strong().size(26.));
                    ui.weak(concat!("Version ", env!("CARGO_PKG_VERSION")));
                    ui.separator();
                    ui.strong("Created by Wahyu Berlianto");
                    ui.hyperlink_to(
                        "github.com/wahyubrr/rallycut",
                        "https://github.com/wahyubrr/rallycut",
                    );
                    self.updates.show(ui, self.job.is_some());
                });
            });
    }
}
fn main() -> eframe::Result<()> {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RallyCut")
            .with_icon(logo())
            .with_inner_size([608., 675.])
            .with_min_inner_size([520., 440.]),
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
