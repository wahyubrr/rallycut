use super::*;
use std::time::Instant;

const FRAME: usize = 384 * 216 * 4;

#[derive(Default)]
pub(super) struct Preview {
    source: usize,
    percent: Option<u8>,
    request: Option<(PathBuf, Vec<String>)>,
    due: Option<Instant>,
    pending: Option<Receiver<Option<Vec<u8>>>>,
    loading_clip: bool,
    clip: Vec<u8>,
    index: usize,
    next: Option<Instant>,
    texture: Option<egui::TextureHandle>,
}

impl App {
    pub(super) fn crop_preview(&mut self, ui: &mut egui::Ui) {
        ui.strong("Crop preview");
        if self.sources.is_empty() {
            ui.weak("Choose a video to preview the crop.");
            return;
        }
        let p = &mut self.preview;
        if self.sources.len() > 1 {
            egui::ComboBox::from_id_salt("preview-source").show_index(
                ui,
                &mut p.source,
                self.sources.len(),
                |i| {
                    self.sources[i]
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                },
            );
        }
        let percent = p.percent.get_or_insert(25);
        ui.add(
            egui::Slider::new(percent, 0..=99)
                .suffix("%")
                .text("Position"),
        );
        let mut args = vec![
            "--smart-crop".to_owned(),
            if self.portrait {
                "portrait"
            } else {
                "landscape"
            }
            .to_owned(),
            "--zoom".to_owned(),
            format!("{:.2}", self.zoom),
            "--preview-percent".to_owned(),
            percent.to_string(),
        ];
        if let Some(position) = self.vertical {
            args.extend(["--vertical".to_owned(), position.to_string()]);
        }
        if self.ball_trail {
            args.push("--ball-trail".to_owned());
        }
        if self.detection != Detection::Fast && !self.court.trim().is_empty() {
            args.extend(["--court".to_owned(), self.court.trim().to_owned()]);
        }
        let request = (self.sources[p.source].clone(), args);
        if p.request.as_ref() != Some(&request) {
            p.request = Some(request.clone());
            p.texture = None;
            p.loading_clip = false;
            p.clip = Vec::new();
            p.next = None;
            p.index = 0;
            p.pending = None;
            p.due = Some(Instant::now() + Duration::from_millis(250));
        }
        if p.loading_clip {
            ui.label("Preparing camera pan…");
        } else if ui
            .button(if p.next.is_some() { "Pause" } else { "Play" })
            .clicked()
        {
            if p.next.is_some() {
                p.next = None;
            } else if p.clip.is_empty() {
                p.loading_clip = true;
                p.due = Some(Instant::now());
            } else {
                p.next = Some(Instant::now());
            }
        }
        if p.due.is_some_and(|due| Instant::now() >= due) {
            p.due = None;
            let (tx, rx) = mpsc::channel();
            p.pending = Some(rx);
            let ctx = ui.ctx().clone();
            let playback = p.loading_clip;
            thread::spawn(move || {
                let frame = engine_path().ok().and_then(|engine| {
                    let mut cmd = Command::new(engine);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x08000000);
                    }
                    if playback {
                        cmd.arg("--preview-play");
                    }
                    let out = cmd.arg("-i").arg(request.0).args(request.1).output().ok()?;
                    let valid = if playback {
                        !out.stdout.is_empty() && out.stdout.len() % FRAME == 0
                    } else {
                        out.stdout.len() == 512 * 288 * 4
                    };
                    (out.status.success() && valid).then_some(out.stdout)
                });
                let _ = tx.send(frame);
                ctx.request_repaint();
            });
        }
        if let Some(Ok(frame)) = p.pending.as_ref().map(Receiver::try_recv) {
            p.pending = None;
            if p.loading_clip {
                p.loading_clip = false;
                p.clip = frame.unwrap_or_default();
                if p.clip.is_empty() {
                    p.texture = None;
                } else {
                    p.next = Some(Instant::now());
                }
            } else {
                let size = if self.portrait {
                    [288, 512]
                } else {
                    [512, 288]
                };
                p.texture = frame.map(|bytes| {
                    ui.ctx().load_texture(
                        "crop-preview",
                        egui::ColorImage::from_rgba_unmultiplied(size, &bytes),
                        egui::TextureOptions::LINEAR,
                    )
                });
            }
        }
        if let Some(next) = p.next {
            if Instant::now() >= next {
                let start = p.index * FRAME;
                let size = if self.portrait {
                    [216, 384]
                } else {
                    [384, 216]
                };
                let image =
                    egui::ColorImage::from_rgba_unmultiplied(size, &p.clip[start..start + FRAME]);
                if let Some(texture) = &mut p.texture {
                    texture.set(image, egui::TextureOptions::LINEAR);
                } else {
                    p.texture = Some(ui.ctx().load_texture(
                        "crop-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                p.index += 1;
                if p.index == p.clip.len() / FRAME {
                    p.index = 0;
                    p.next = None;
                } else {
                    p.next = Some(next + Duration::from_millis(50));
                }
            }
            if let Some(due) = p.next {
                ui.ctx()
                    .request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
        ui.vertical_centered(|ui| {
            ui.set_min_height(210.);
            if let Some(image) = &p.texture {
                let size = image.size_vec2();
                ui.image((
                    image.id(),
                    size * (210. / size.y).min(ui.available_width() / size.x),
                ));
            } else if p.pending.is_some() || p.due.is_some() {
                ui.spinner();
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            } else {
                ui.label("Preview unavailable. Try another position or video.");
            }
        });
        ui.weak("Up to 5 seconds • Auto-pan • No sound or trail");
    }
}
