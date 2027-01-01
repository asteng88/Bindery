//! Elegant ModernRust desktop interface for Bindery.

use bindery_core::{
    merge_archives, read_jwlibrary, write_jwlibrary, ConflictPolicy, JwlArchive, MergeOptions,
    MergeResult, LATEST_SCHEMA_VERSION,
};
use eframe::egui;
use egui::{
    vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use modernrust::{
    chip, fluent_switch, icons, modern_button, progress_bar, pulsing_button, section_card,
    segmented_pill, ButtonVariant, Icon, Role, ThemePalette, ThemePreset, ToastStack,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

enum BgMessage {
    Loaded(Result<JwlArchive, (PathBuf, String)>),
    ExportDone(Result<(PathBuf, String), String>),
}

pub struct BinderyApp {
    theme: ThemePreset,
    archives: Vec<JwlArchive>,
    options: MergeOptions,
    preview: Option<MergeResult>,
    active_tab: usize,
    note_search: String,
    toasts: ToastStack,
    bg_rx: Option<Receiver<BgMessage>>,
    loading_count: usize,
    exporting: bool,
    last_exported: Option<(PathBuf, String)>,
    app_icon_tex: Option<egui::TextureHandle>,
    show_settings_modal: bool,
}

impl Default for BinderyApp {
    fn default() -> Self {
        Self {
            theme: ThemePreset::FluentDark,
            archives: Vec::new(),
            options: MergeOptions::default(),
            preview: None,
            active_tab: 0,
            note_search: String::new(),
            toasts: ToastStack::default(),
            bg_rx: None,
            loading_count: 0,
            exporting: false,
            last_exported: None,
            app_icon_tex: None,
            show_settings_modal: false,
        }
    }
}

impl BinderyApp {
    fn recompute_preview(&mut self) {
        if self.archives.is_empty() {
            self.preview = None;
        } else {
            self.preview = Some(merge_archives(&self.archives, &self.options));
        }
    }

    fn load_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let valid: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| {
                !self
                    .archives
                    .iter()
                    .any(|a| a.source_path.as_deref() == Some(p.as_path()))
            })
            .collect();
        if valid.is_empty() {
            return;
        }
        self.loading_count += valid.len();
        let (tx, rx) = mpsc::channel();
        self.bg_rx = Some(rx);
        let ctx_clone = ctx.clone();
        thread::spawn(move || {
            for path in valid {
                let res = read_jwlibrary(&path).map_err(|e| (path.clone(), format!("{e:#}")));
                let _ = tx.send(BgMessage::Loaded(res));
                ctx_clone.request_repaint();
            }
        });
    }

    fn start_export(&mut self, out_path: PathBuf, ctx: &egui::Context) {
        let Some(merged) = self.preview.as_ref().map(|p| p.archive.clone()) else {
            return;
        };
        self.exporting = true;
        self.last_exported = None;
        let (tx, rx) = mpsc::channel();
        self.bg_rx = Some(rx);
        let ctx_clone = ctx.clone();
        thread::spawn(move || {
            let res = write_jwlibrary(&merged, &out_path)
                .map(|hash| (out_path, hash))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(BgMessage::ExportDone(res));
            ctx_clone.request_repaint();
        });
    }

    fn poll_background(&mut self, now: f64) {
        let mut changed = false;
        let mut clear_rx = false;
        if let Some(rx) = &self.bg_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    BgMessage::Loaded(Ok(arch)) => {
                        self.loading_count = self.loading_count.saturating_sub(1);
                        let name = arch.display_device();
                        let ver = arch.effective_schema_version();
                        self.archives.push(arch);
                        changed = true;
                        self.toasts.push(
                            "Backup Loaded",
                            format!("{name} (schema v{ver})"),
                            Role::Success,
                            now,
                        );
                    }
                    BgMessage::Loaded(Err((path, err))) => {
                        self.loading_count = self.loading_count.saturating_sub(1);
                        let fname = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("file");
                        self.toasts.push(
                            "Failed to Load Backup",
                            format!("{fname}: {err}"),
                            Role::Danger,
                            now,
                        );
                    }
                    BgMessage::ExportDone(Ok((path, hash))) => {
                        self.exporting = false;
                        clear_rx = true;
                        let fname = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("merged.jwlibrary")
                            .to_string();
                        self.last_exported = Some((path, hash));
                        self.toasts.push(
                            "Export Complete",
                            format!("Saved {fname} (Schema v{LATEST_SCHEMA_VERSION})"),
                            Role::Success,
                            now,
                        );
                    }
                    BgMessage::ExportDone(Err(err)) => {
                        self.exporting = false;
                        clear_rx = true;
                        self.toasts.push("Export Failed", err, Role::Danger, now);
                    }
                }
            }
            if self.loading_count == 0 && !self.exporting {
                clear_rx = true;
            }
        }
        if clear_rx {
            self.bg_rx = None;
        }
        if changed {
            self.recompute_preview();
        }
    }
}

impl eframe::App for BinderyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.poll_background(now);

        let palette = self.theme.palette();
        palette.apply_to_egui(&ctx);

        if self.app_icon_tex.is_none() {
            if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/bindery_header.png")) {
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                self.app_icon_tex = Some(ctx.load_texture(
                    "bindery_app_icon",
                    img,
                    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                ));
            }
        }

        // Handle OS drag-and-drop of .jwlibrary files
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("jwlibrary"))
                        .unwrap_or(false)
                })
                .collect()
        });
        if !dropped.is_empty() {
            self.load_paths(dropped, &ctx);
        }

        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

        // ---------------------------------------------------------------------
        // Top Header Bar
        // ---------------------------------------------------------------------
        egui::Panel::top("bindery_top_bar")
            .frame(
                Frame::new()
                    .fill(palette.surface)
                    .stroke(Stroke::new(1.0, palette.border))
                    .inner_margin(Margin::symmetric(18, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Brand emblem (crisp Lanczos + mipmapped Bindery icon)
                    if let Some(ref tex) = self.app_icon_tex {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(vec2(40.0, 40.0))
                                .corner_radius(CornerRadius::same(8)),
                        );
                    } else {
                        let (icon_r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        ui.painter().rect_filled(
                            icon_r,
                            CornerRadius::same(8),
                            palette.role_subtle_bg(Role::Primary),
                        );
                        icons::draw(
                            ui.painter(),
                            icon_r.shrink(6.0),
                            Icon::BookMarked,
                            palette.primary,
                            palette.primary,
                        );
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Bindery")
                                .strong()
                                .size(17.0)
                                .color(palette.fg),
                        );
                        ui.label(
                            RichText::new(format!(
                                "JW Library Backup Merger  ·  Outputs Schema v{LATEST_SCHEMA_VERSION}"
                            ))
                            .size(11.0)
                            .color(palette.fg_muted),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if modern_button(
                            ui,
                            &palette,
                            "Settings",
                            Role::Secondary,
                            ButtonVariant::Outline,
                            Some(Icon::Settings),
                        )
                        .clicked()
                        {
                            self.show_settings_modal = true;
                        }

                        ui.add_space(6.0);

                        // Theme picker (Bindery-curated list: excludes RCCP themes & renames Dracula)
                        egui::ComboBox::from_id_salt("bindery_theme_picker")
                            .selected_text(theme_display_name(self.theme))
                            .width(142.0)
                            .show_ui(ui, |ui| {
                                for &preset in BINDERY_THEMES {
                                    ui.selectable_value(&mut self.theme, preset, theme_display_name(preset));
                                }
                            });

                        ui.label(RichText::new("Theme").size(11.5).color(palette.fg_muted));
                    });
                });
            });

        // ---------------------------------------------------------------------
        // Subtle Bottom Legal Footer
        // ---------------------------------------------------------------------
        egui::Panel::bottom("bindery_bottom_bar")
            .frame(
                Frame::new()
                    .fill(palette.surface)
                    .stroke(Stroke::new(1.0, palette.border))
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Made by Station88 - Andrew Thomas  ·  © 2026 Station88 - Andrew Thomas  ·  Unofficial tool, not affiliated with Watch Tower Bible and Tract Society of Pennsylvania.",
                        )
                        .size(10.5)
                        .color(palette.fg_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .link(RichText::new("Legal & Trademark Notice").size(10.5).color(palette.primary))
                            .clicked()
                        {
                            self.show_settings_modal = true;
                        }
                        ui.label(RichText::new("·").size(10.5).color(palette.fg_muted));
                        ui.hyperlink_to(
                            RichText::new("station88retro.com").size(10.5).color(palette.primary),
                            "https://station88retro.com",
                        );
                    });
                });
            });

        // ---------------------------------------------------------------------
        // Right Action & Options Sidebar
        // ---------------------------------------------------------------------
        egui::Panel::right("bindery_right_panel")
            .resizable(false)
            .exact_size(328.0)
            .frame(
                Frame::new()
                    .fill(palette.bg)
                    .inner_margin(Margin {
                        left: 8,
                        top: 14,
                        right: 16,
                        bottom: 14,
                    }),
            )
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    let mut opts_changed = false;

                    // 1. Conflict Resolution Card
                    section_card(ui, &palette, Some("Conflict Resolution"), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for policy in [
                                ConflictPolicy::NewestWins,
                                ConflictPolicy::KeepBoth,
                                ConflictPolicy::PriorityOrder,
                            ] {
                                if chip(ui, &palette, policy.label(), self.options.conflict_policy == policy).clicked() {
                                    self.options.conflict_policy = policy;
                                    opts_changed = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.options.conflict_policy.description())
                                .size(11.5)
                                .color(palette.fg_muted),
                        );
                    });

                    ui.add_space(10.0);

                    // 2. Content Selection Card
                    section_card(ui, &palette, Some("Include in Unified Backup"), |ui| {
                        let prev = (
                            self.options.include_notes,
                            self.options.include_highlights,
                            self.options.include_bookmarks,
                            self.options.include_tags,
                            self.options.include_playlists,
                            self.options.include_input_fields,
                        );
                        fluent_switch(ui, &palette, "Notes", &mut self.options.include_notes);
                        ui.add_space(4.0);
                        fluent_switch(ui, &palette, "Highlights (UserMarks)", &mut self.options.include_highlights);
                        ui.add_space(4.0);
                        fluent_switch(ui, &palette, "Bookmarks", &mut self.options.include_bookmarks);
                        ui.add_space(4.0);
                        fluent_switch(ui, &palette, "Tags & Categories", &mut self.options.include_tags);
                        ui.add_space(4.0);
                        fluent_switch(ui, &palette, "Playlists & Media", &mut self.options.include_playlists);
                        ui.add_space(4.0);
                        fluent_switch(ui, &palette, "Study Input Fields", &mut self.options.include_input_fields);

                        let next = (
                            self.options.include_notes,
                            self.options.include_highlights,
                            self.options.include_bookmarks,
                            self.options.include_tags,
                            self.options.include_playlists,
                            self.options.include_input_fields,
                        );
                        if prev != next {
                            opts_changed = true;
                        }
                    });

                    ui.add_space(10.0);

                    // 3. Output & Export Card
                    section_card(ui, &palette, Some("Output Archive"), |ui| {
                        ui.label(
                            RichText::new("Device Name in Manifest")
                                .size(11.5)
                                .color(palette.fg_muted),
                        );
                        ui.add_space(2.0);
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.options.output_device_name)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Bindery"),
                            )
                            .changed()
                        {
                            opts_changed = true;
                        }
                        ui.add_space(8.0);

                        // Format badge (dynamically reflects Schema v16 or adopted future schema v17+)
                        let target_ver = self
                            .preview
                            .as_ref()
                            .map(|p| p.report.target_schema_version)
                            .unwrap_or(LATEST_SCHEMA_VERSION);
                        let is_adopted = target_ver > LATEST_SCHEMA_VERSION;
                        let badge_role = if is_adopted { Role::Info } else { Role::Success };
                        let badge_color = if is_adopted { palette.info } else { palette.success };
                        let badge_label = if is_adopted {
                            format!("Target Format: Schema v{target_ver} (Adopted)")
                        } else {
                            format!("Target Format: Schema v{target_ver} (Latest)")
                        };

                        Frame::new()
                            .fill(palette.role_subtle_bg(badge_role))
                            .corner_radius(CornerRadius::same(palette.radius_sm))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    icons::draw(ui.painter(), ir, Icon::ShieldCheck, badge_color, badge_color);
                                    ui.label(
                                        RichText::new(badge_label)
                                            .size(11.5)
                                            .strong()
                                            .color(badge_color),
                                    );
                                });
                            });

                        ui.add_space(12.0);

                        let can_export = !self.archives.is_empty() && !self.exporting && self.loading_count == 0;
                        let should_pulse = self.archives.len() >= 2 && can_export;

                        ui.add_enabled_ui(can_export, |ui| {
                            let label = if self.exporting {
                                "Merging & Packaging…"
                            } else if self.archives.len() == 1 {
                                "Upgrade & Export .jwlibrary"
                            } else {
                                "Merge & Export .jwlibrary"
                            };
                            if pulsing_button(
                                ui,
                                &palette,
                                label,
                                Role::Primary,
                                ButtonVariant::Filled,
                                Some(Icon::Merge),
                                should_pulse,
                            )
                            .clicked()
                            {
                                let default_name = self
                                    .preview
                                    .as_ref()
                                    .map(|p| p.archive.file_name.clone())
                                    .unwrap_or_else(|| "UserdataBackup_Bindery.jwlibrary".to_string());
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("Save Unified JW Library Backup")
                                    .set_file_name(&default_name)
                                    .add_filter("JW Library Backup", &["jwlibrary"])
                                    .save_file()
                                {
                                    self.start_export(path, &ctx);
                                }
                            }
                        });

                        if self.exporting {
                            ui.add_space(8.0);
                            progress_bar(ui, &palette, 0.72, Role::Primary, false);
                        }

                        if let Some((ref path, ref hash)) = self.last_exported {
                            ui.add_space(10.0);
                            Frame::new()
                                .fill(palette.surface_alt)
                                .stroke(Stroke::new(1.0, palette.success))
                                .corner_radius(CornerRadius::same(palette.radius_sm))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Unified backup exported!")
                                            .strong()
                                            .size(12.5)
                                            .color(palette.success),
                                    );
                                    ui.label(
                                        RichText::new(
                                            path.file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("output.jwlibrary"),
                                        )
                                        .size(11.5)
                                        .color(palette.fg),
                                    );
                                    ui.label(
                                        RichText::new(format!("SHA-256: {}…", &hash[..16.min(hash.len())]))
                                            .monospace()
                                            .size(10.5)
                                            .color(palette.fg_muted),
                                    );
                                    ui.add_space(6.0);
                                    if modern_button(
                                        ui,
                                        &palette,
                                        "Show in Folder",
                                        Role::Success,
                                        ButtonVariant::Outline,
                                        Some(Icon::FolderOpen),
                                    )
                                    .clicked()
                                    {
                                        reveal_in_file_manager(path);
                                    }
                                });
                        }
                    });

                    if opts_changed {
                        self.recompute_preview();
                    }
                });
            });

        // ---------------------------------------------------------------------
        // Central Workspace
        // ---------------------------------------------------------------------
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.bg)
                    .inner_margin(Margin {
                        left: 16,
                        top: 14,
                        right: 8,
                        bottom: 14,
                    }),
            )
            .show(ui, |ui| {
                if self.archives.is_empty() && self.loading_count == 0 {
                    self.show_empty_dropzone(ui, &ctx, &palette);
                } else {
                    self.show_workspace(ui, &ctx, &palette);
                }
            });

        // Drag-and-drop visual overlay
        if hovering_files {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("bindery_dnd_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(&ctx, |ui| {
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(140));
                    let inner = screen.shrink(40.0);
                    ui.painter().rect_stroke(
                        inner,
                        CornerRadius::same(16),
                        Stroke::new(2.5, palette.primary),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        screen.center(),
                        Align2::CENTER_CENTER,
                        "Drop .jwlibrary backup files here to add them",
                        FontId::proportional(20.0),
                        Color32::WHITE,
                    );
                });
        }

        // Settings & Legal Disclaimer modal
        if self.show_settings_modal {
            self.show_settings_and_legal_modal(&ctx, &palette);
        }

        // Toast stack
        self.toasts.show(&ctx, &palette);
    }
}

impl BinderyApp {
    fn show_empty_dropzone(&mut self, ui: &mut Ui, ctx: &egui::Context, palette: &ThemePalette) {
        let avail = ui.available_size();
        ui.vertical_centered(|ui| {
            ui.add_space((avail.y * 0.16).max(24.0));
            Frame::new()
                .fill(palette.surface)
                .stroke(Stroke::new(1.5, palette.border_strong))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(36, 36))
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.vertical_centered(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                        ui.painter().rect_filled(
                            ir,
                            CornerRadius::same(14),
                            palette.role_subtle_bg(Role::Primary),
                        );
                        icons::draw(
                            ui.painter(),
                            ir.shrink(12.0),
                            Icon::DatabaseBackup,
                            palette.primary,
                            palette.primary,
                        );
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Drop your JW Library backups here")
                                .strong()
                                .size(20.0)
                                .color(palette.fg),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Bindery inspects each .jwlibrary file across any schema version, \
                                 merges notes, highlights, bookmarks, tags, and playlists cleanly, \
                                 and exports a single verified Schema v16 backup ready for JW Library.",
                            )
                            .size(13.0)
                            .color(palette.fg_muted),
                        );
                        ui.add_space(20.0);
                        if modern_button(
                            ui,
                            palette,
                            "Add .jwlibrary Backups…",
                            Role::Primary,
                            ButtonVariant::Filled,
                            Some(Icon::FolderPlus),
                        )
                        .clicked()
                        {
                            if let Some(files) = rfd::FileDialog::new()
                                .set_title("Select JW Library Backups")
                                .add_filter("JW Library Backup", &["jwlibrary"])
                                .pick_files()
                            {
                                self.load_paths(files, ctx);
                            }
                        }
                    });
                });
        });
    }

    fn show_workspace(&mut self, ui: &mut Ui, ctx: &egui::Context, palette: &ThemePalette) {
        // 1. Loaded Backups Card
        let mut action_remove: Option<usize> = None;
        let mut action_move_up: Option<usize> = None;
        let mut action_move_down: Option<usize> = None;
        let mut clicked_add = false;
        let mut clicked_clear = false;

        section_card(ui, palette, None, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Source Backups ({})", self.archives.len()))
                        .strong()
                        .size(14.5)
                        .color(palette.fg),
                );
                if self.loading_count > 0 {
                    ui.label(
                        RichText::new(format!("Loading {}…", self.loading_count))
                            .size(12.0)
                            .color(palette.info),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if modern_button(
                        ui,
                        palette,
                        "Clear",
                        Role::Danger,
                        ButtonVariant::Ghost,
                        Some(Icon::Trash),
                    )
                    .clicked()
                    {
                        clicked_clear = true;
                    }
                    if modern_button(
                        ui,
                        palette,
                        "Add Backups…",
                        Role::Primary,
                        ButtonVariant::Outline,
                        Some(Icon::Plus),
                    )
                    .clicked()
                    {
                        clicked_add = true;
                    }
                });
            });

            ui.add_space(8.0);

            ScrollArea::vertical()
                .id_salt("source_backups_list")
                .max_height(210.0)
                .show(ui, |ui| {
                    let count = self.archives.len();
                    for (idx, arch) in self.archives.iter().enumerate() {
                        let stats = arch.stats();
                        let ver = arch.effective_schema_version();
                        Frame::new()
                            .fill(palette.surface_alt)
                            .stroke(Stroke::new(1.0, palette.border))
                            .corner_radius(CornerRadius::same(palette.radius_sm))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("{}. {}", idx + 1, arch.display_device()))
                                                    .strong()
                                                    .size(13.0)
                                                    .color(palette.fg),
                                            );
                                            // Schema version badge
                                            let target_ver = self
                                                .preview
                                                .as_ref()
                                                .map(|p| p.report.target_schema_version)
                                                .unwrap_or(LATEST_SCHEMA_VERSION);
                                            let (badge_text, badge_role) = if ver == target_ver && ver > LATEST_SCHEMA_VERSION {
                                                (format!("v{ver} · Adopted"), Role::Info)
                                            } else if ver == target_ver {
                                                (format!("v{ver} · Latest"), Role::Success)
                                            } else {
                                                (format!("v{ver} → v{target_ver} Upgrade"), Role::Warning)
                                            };
                                            draw_pill(ui, palette, &badge_text, badge_role);

                                            ui.label(
                                                RichText::new(format_bytes(arch.file_size_bytes))
                                                    .size(11.0)
                                                    .color(palette.fg_muted),
                                            );
                                        });
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  ·  Modified: {}",
                                                arch.file_name,
                                                if arch.last_modified.is_empty() {
                                                    "Unknown"
                                                } else {
                                                    &arch.last_modified
                                                }
                                            ))
                                            .size(11.0)
                                            .color(palette.fg_muted),
                                        );
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "{} Notes  ·  {} Highlights  ·  {} Bookmarks  ·  {} Tags  ·  {} Playlists  ·  {} Media",
                                                stats.notes,
                                                stats.highlights,
                                                stats.bookmarks,
                                                stats.tags,
                                                stats.playlists,
                                                stats.media_files,
                                            ))
                                            .size(11.5)
                                            .color(palette.fg),
                                        );
                                    });

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_action_btn(ui, palette, Icon::Close, "Remove backup", Role::Danger).clicked() {
                                            action_remove = Some(idx);
                                        }
                                        if idx + 1 < count
                                            && icon_action_btn(ui, palette, Icon::ChevronDown, "Move down", Role::Secondary).clicked()
                                        {
                                            action_move_down = Some(idx);
                                        }
                                        if idx > 0
                                            && icon_action_btn(ui, palette, Icon::ChevronUp, "Move up", Role::Secondary).clicked()
                                        {
                                            action_move_up = Some(idx);
                                        }
                                    });
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
        });

        if clicked_add {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Add JW Library Backups")
                .add_filter("JW Library Backup", &["jwlibrary"])
                .pick_files()
            {
                self.load_paths(files, ctx);
            }
        }
        if clicked_clear {
            self.archives.clear();
            self.preview = None;
            self.last_exported = None;
            return;
        }
        if let Some(i) = action_remove {
            self.archives.remove(i);
            self.recompute_preview();
        } else if let Some(i) = action_move_up {
            self.archives.swap(i, i - 1);
            self.recompute_preview();
        } else if let Some(i) = action_move_down {
            self.archives.swap(i, i + 1);
            self.recompute_preview();
        }

        ui.add_space(10.0);

        // 2. Unified Preview & Inspector Card
        let Some(ref preview) = self.preview else {
            return;
        };
        let report = &preview.report;
        let out_stats = &report.output_stats;

        section_card(ui, palette, None, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Unified Merge Preview")
                        .strong()
                        .size(14.5)
                        .color(palette.fg),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let conflict_tab = if report.conflicts.is_empty() {
                        "Conflicts (0)".to_string()
                    } else {
                        format!("Conflicts ({})", report.conflicts.len())
                    };
                    let tabs = ["Overview", "Notes", conflict_tab.as_str()];
                    segmented_pill(ui, palette, "preview_tabs", &tabs, &mut self.active_tab);
                });
            });
            ui.add_space(10.0);

            match self.active_tab {
                0 => {
                    // Overview metric grid
                    ui.horizontal_wrapped(|ui| {
                        metric_tile(ui, palette, "Notes", out_stats.notes, report.deduplicated_notes, Role::Primary);
                        metric_tile(ui, palette, "Highlights", out_stats.highlights, report.deduplicated_highlights, Role::Info);
                        metric_tile(ui, palette, "Bookmarks", out_stats.bookmarks, report.deduplicated_bookmarks, Role::Success);
                        metric_tile(ui, palette, "Tags", out_stats.tags, report.deduplicated_tags, Role::Secondary);
                        metric_tile(ui, palette, "Locations", out_stats.locations, report.deduplicated_locations, Role::Secondary);
                        metric_tile(ui, palette, "Playlists", out_stats.playlists, 0, Role::Primary);
                        metric_tile(ui, palette, "Media Files", out_stats.media_files, 0, Role::Info);
                        metric_tile(ui, palette, "Input Fields", out_stats.input_fields, 0, Role::Secondary);
                        if out_stats.extra_tables > 0 {
                            metric_tile(ui, palette, "Future Rows", out_stats.extra_rows, 0, Role::Info);
                        }
                    });

                    ui.add_space(10.0);

                    if let Some(ref adopted) = report.adopted_future_schema {
                        Frame::new()
                            .fill(palette.role_subtle_bg(Role::Info))
                            .corner_radius(CornerRadius::same(palette.radius_sm))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Future Schema Forward-Compatibility Active")
                                        .strong()
                                        .size(12.5)
                                        .color(palette.info),
                                );
                                ui.label(RichText::new(adopted).size(11.5).color(palette.fg));
                            });
                        ui.add_space(8.0);
                    }

                    if !report.schema_upgrades.is_empty() {
                        Frame::new()
                            .fill(palette.role_subtle_bg(Role::Warning))
                            .corner_radius(CornerRadius::same(palette.radius_sm))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Automatic Schema Upgrades")
                                        .strong()
                                        .size(12.5)
                                        .color(palette.warning),
                                );
                                for upg in &report.schema_upgrades {
                                    ui.label(RichText::new(format!("• {upg}")).size(11.5).color(palette.fg));
                                }
                            });
                        ui.add_space(8.0);
                    }

                    if !report.warnings.is_empty() {
                        for w in &report.warnings {
                            ui.label(RichText::new(format!("⚠ {w}")).size(11.5).color(palette.warning));
                        }
                    }

                    ui.label(
                        RichText::new(format!(
                            "Merging {} backup(s) into {} unified records with full SQLite integrity & foreign-key verification.",
                            report.source_count,
                            out_stats.notes
                                + out_stats.highlights
                                + out_stats.block_ranges
                                + out_stats.bookmarks
                                + out_stats.tags
                                + out_stats.tag_maps
                                + out_stats.locations
                                + out_stats.playlists
                                + out_stats.input_fields
                        ))
                        .size(12.0)
                        .color(palette.fg_muted),
                    );
                }
                1 => {
                    // Notes Browser
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Search Notes:").size(12.0).color(palette.fg_muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.note_search)
                                .desired_width(280.0)
                                .hint_text("Filter by title or content…"),
                        );
                    });
                    ui.add_space(6.0);

                    let q = self.note_search.to_lowercase();
                    ScrollArea::vertical()
                        .id_salt("notes_preview_scroll")
                        .max_height(ui.available_height().max(180.0))
                        .show(ui, |ui| {
                            let mut shown = 0usize;
                            for note in &preview.archive.notes {
                                let title = note.title.as_deref().unwrap_or("(Untitled)");
                                let content = note.content.as_deref().unwrap_or("");
                                if !q.is_empty()
                                    && !title.to_lowercase().contains(&q)
                                    && !content.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                shown += 1;
                                if shown > 150 {
                                    ui.label(
                                        RichText::new("Showing first 150 matching notes…")
                                            .size(11.5)
                                            .color(palette.fg_muted),
                                    );
                                    break;
                                }
                                Frame::new()
                                    .fill(palette.surface_alt)
                                    .corner_radius(CornerRadius::same(palette.radius_sm))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(title).strong().size(12.5).color(palette.fg));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new(&note.last_modified)
                                                        .size(10.5)
                                                        .color(palette.fg_muted),
                                                );
                                            });
                                        });
                                        if !content.is_empty() {
                                            let snippet: String = content.chars().take(160).collect();
                                            let display = if content.chars().count() > 160 {
                                                format!("{snippet}…")
                                            } else {
                                                snippet
                                            };
                                            ui.label(
                                                RichText::new(display.replace('\n', " "))
                                                    .size(11.5)
                                                    .color(palette.fg_muted),
                                            );
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                            if shown == 0 {
                                ui.label(
                                    RichText::new("No notes match your filter.")
                                        .size(12.0)
                                        .color(palette.fg_muted),
                                );
                            }
                        });
                }
                _ => {
                    // Conflicts tab
                    if report.conflicts.is_empty() {
                        Frame::new()
                            .fill(palette.role_subtle_bg(Role::Success))
                            .corner_radius(CornerRadius::same(palette.radius_sm))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Zero conflicts detected!")
                                        .strong()
                                        .size(13.5)
                                        .color(palette.success),
                                );
                                ui.label(
                                    RichText::new(
                                        "All overlapping notes, highlights, tags, and bookmarks are identical or cleanly additive.",
                                    )
                                    .size(12.0)
                                    .color(palette.fg),
                                );
                            });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("conflicts_scroll")
                            .max_height(ui.available_height().max(180.0))
                            .show(ui, |ui| {
                                for c in &report.conflicts {
                                    Frame::new()
                                        .fill(palette.surface_alt)
                                        .corner_radius(CornerRadius::same(palette.radius_sm))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                draw_pill(ui, palette, &c.kind, Role::Warning);
                                                ui.label(RichText::new(&c.identifier).strong().size(12.5).color(palette.fg));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    ui.label(RichText::new(&c.resolution).size(11.5).color(palette.primary));
                                                });
                                            });
                                            ui.label(RichText::new(&c.detail).size(11.0).color(palette.fg_muted));
                                        });
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }
            }
        });
    }
}

const BINDERY_THEMES: &[ThemePreset] = &[
    ThemePreset::FluentLight,
    ThemePreset::FluentDark,
    ThemePreset::Cosmo,
    ThemePreset::Darkly,
    ThemePreset::Cyborg,
    ThemePreset::Minty,
    ThemePreset::Dracula,
    ThemePreset::ObsidianPaper,
];

fn theme_display_name(preset: ThemePreset) -> &'static str {
    match preset {
        ThemePreset::Dracula => "Midnight Plum",
        other => other.palette().name,
    }
}

impl BinderyApp {
    fn show_settings_and_legal_modal(&mut self, ctx: &egui::Context, palette: &ThemePalette) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_settings_modal = false;
            return;
        }

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("bindery_legal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(135));
                if resp.clicked() {
                    self.show_settings_modal = false;
                }
            });

        let modal_w = (screen.width() - 64.0).clamp(500.0, 680.0);
        let modal_h = (screen.height() - 64.0).clamp(420.0, 600.0);
        let mut still_open = true;

        egui::Window::new("Settings & Legal Notice")
            .id(egui::Id::unique("bindery_settings_legal_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .fixed_size(vec2(modal_w, modal_h))
            .max_width(modal_w)
            .max_height(modal_h)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(
                Frame::new()
                    .fill(palette.bg)
                    .stroke(Stroke::new(1.0, palette.border_strong))
                    .corner_radius(CornerRadius::same(palette.radius_lg))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                let inner_w = (modal_w - 36.0).max(460.0);
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);

                // Modal Header
                ui.horizontal(|ui| {
                    if let Some(ref tex) = self.app_icon_tex {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(vec2(28.0, 28.0))
                                .corner_radius(CornerRadius::same(6)),
                        );
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("Bindery v{} — Settings & Legal", env!("CARGO_PKG_VERSION")))
                                .strong()
                                .size(16.0)
                                .color(palette.fg),
                        );
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Made by Station88 - Andrew Thomas  ·  Copyright © 2026 Station88 - Andrew Thomas  ·")
                                    .size(11.0)
                                    .color(palette.fg_muted),
                            );
                            ui.hyperlink_to(
                                RichText::new("station88retro.com").size(11.0).color(palette.primary),
                                "https://station88retro.com",
                            );
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if modern_button(ui, palette, "Close", Role::Secondary, ButtonVariant::Ghost, Some(Icon::Close)).clicked() {
                            still_open = false;
                        }
                    });
                });

                ui.add_space(10.0);

                // Appearance Card
                section_card(ui, palette, Some("Appearance"), |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Application Theme").size(12.5).color(palette.fg));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("bindery_modal_theme_picker")
                                .selected_text(theme_display_name(self.theme))
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for &preset in BINDERY_THEMES {
                                        ui.selectable_value(&mut self.theme, preset, theme_display_name(preset));
                                    }
                                });
                        });
                    });
                });

                ui.add_space(10.0);

                // Legal & Trademark Disclaimer Card
                section_card(ui, palette, Some("Legal & Trademark Disclaimer"), |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("bindery_legal_scroll")
                        .max_height((modal_h - 210.0).max(200.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            let sections: &[(&str, &str)] = &[
                                (
                                    "1. No Affiliation or Endorsement",
                                    "Bindery is an independent, unofficial software utility created for personal backup management. It is NOT affiliated with, endorsed by, sponsored by, authorized by, or in any way officially connected with the Watch Tower Bible and Tract Society of Pennsylvania, Watchtower Bible and Tract Society of New York, Inc., Christian Congregation of Jehovah's Witnesses, International Bible Students Association, or any of their subsidiaries, affiliates, or representatives.",
                                ),
                                (
                                    "2. Trademark Ownership & Nominative Fair Use",
                                    "\"JW Library\", \"JW.ORG\", \"Watchtower\", and all related names, marks, emblems, and logos are trademarks or registered trademarks of the Watch Tower Bible and Tract Society of Pennsylvania and/or its affiliated entities. Any reference to \"JW Library\" or the \".jwlibrary\" file extension in this application or its documentation is made solely for descriptive and interoperability purposes (nominative fair use) to indicate compatibility with user-exported backup files.",
                                ),
                                (
                                    "3. No Copyrighted Content Included",
                                    "Bindery does not include, host, download, scrape, distribute, or reproduce any copyrighted publications, text, audio, video, artwork, or proprietary software belonging to Watch Tower Bible and Tract Society of Pennsylvania or JW.ORG. This tool operates exclusively offline on personal user-data backup archives (.jwlibrary) provided directly by the user, containing only the user's own notes, highlights, bookmarks, tags, and playlists.",
                                ),
                                (
                                    "4. Privacy & Offline Operation",
                                    "All inspection, merging, and exporting happen 100% locally on your device. Bindery does not transmit your backup files, notes, or personal data to any external server.",
                                ),
                                (
                                    "5. Disclaimer of Warranty & Limitation of Liability",
                                    "Bindery is provided \"AS IS\", without warranty of any kind, express or implied, including but not limited to warranties of merchantability, fitness for a particular purpose, or compatibility with future third-party updates. You are solely responsible for preserving original copies of your backup files before merging or importing. In no event shall the authors or copyright holders be liable for any claim, damages, data loss, or other liability arising from the use of this software.",
                                ),
                            ];

                            for (heading, body) in sections {
                                ui.label(RichText::new(*heading).strong().size(12.5).color(palette.fg));
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(*body).size(11.5).color(palette.fg_muted),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(8.0);
                            }
                        });
                });
            });

        if !still_open {
            self.show_settings_modal = false;
        }
    }
}

fn draw_pill(ui: &mut Ui, palette: &ThemePalette, text: &str, role: Role) {
    let w = (text.chars().count() as f32 * 6.4 + 14.0).max(48.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 19.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), palette.role_subtle_bg(role));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.0),
        palette.role_color(role),
    );
}

fn metric_tile(
    ui: &mut Ui,
    palette: &ThemePalette,
    label: &str,
    value: usize,
    deduped: usize,
    role: Role,
) {
    Frame::new()
        .fill(palette.surface_alt)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(palette.radius_sm))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(118.0);
            ui.label(RichText::new(label).size(11.0).color(palette.fg_muted));
            ui.label(
                RichText::new(format!("{value}"))
                    .strong()
                    .size(19.0)
                    .color(palette.role_color(role)),
            );
            let sub = if deduped > 0 {
                format!("{deduped} merged dupes")
            } else {
                "unified".to_string()
            };
            ui.label(RichText::new(sub).size(10.0).color(palette.fg_muted));
        });
}

fn icon_action_btn(
    ui: &mut Ui,
    palette: &ThemePalette,
    icon: Icon,
    tooltip: &str,
    role: Role,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(palette.radius_sm),
            palette.role_subtle_bg(role),
        );
    }
    let col = if resp.hovered() {
        palette.role_color(role)
    } else {
        palette.fg_muted
    };
    icons::draw(ui.painter(), rect.shrink(6.0), icon, col, col);
    resp.on_hover_text(tooltip)
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn reveal_in_file_manager(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", &path.display().to_string()])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}
