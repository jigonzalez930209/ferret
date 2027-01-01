//! Copy engine, language, presets, layout, media, usage and general settings (`page_copy`, `page_general`).
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::entry::{SortDir, SortKey};
use ferret_core::i18n::tr;
use ferret_core::props::HashAlgo;
use ferret_core::settings::{ConflictPolicy, Turns, ViewMode};
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;
use crate::preferences::{folded, heading, setting};

use super::switch_grid;

impl App {
    pub(super) fn page_copy(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        Label::new(tr("Copy Engine")).strong().show(ui);
        ui.add_space(6.0);
        let mut changed = switch_grid(
            ui,
            &mut [(
                &mut self.settings.copy.verify,
                tr("Verify every file with a checksum after copying"),
            )],
        );
        let algos = [
            (HashAlgo::Blake3, tr("BLAKE3 (fast)").to_owned()),
            (HashAlgo::Sha256, "SHA-256".to_owned()),
        ];
        changed |= setting(
            ui,
            tr("Checksum"),
            tr("How a copy is compared with its original, when verifying."),
            |ui| {
                Select::new(tr("Checksum"), &mut self.settings.copy.hash, &algos)
                    .width(230.0)
                    .show(ui)
            },
        );
        let policies = [
            (ConflictPolicy::Ask, tr("Ask").to_owned()),
            (ConflictPolicy::Overwrite, tr("Overwrite").to_owned()),
            (ConflictPolicy::OverwriteIfNewer, tr("Overwrite if newer").to_owned()),
            (ConflictPolicy::Skip, tr("Skip").to_owned()),
            (ConflictPolicy::Rename, tr("Keep both (rename)").to_owned()),
        ];
        changed |= setting(
            ui,
            tr("When a file exists"),
            tr("What happens when the destination has one with that name."),
            |ui| {
                Select::new(tr("When a file exists"), &mut self.settings.copy.conflict, &policies)
                    .width(230.0)
                    .show(ui)
            },
        );
        let buffers = [
            (256u32, "256 KiB".to_owned()),
            (1024, "1 MiB".to_owned()),
            (4096, "4 MiB".to_owned()),
            (16384, "16 MiB".to_owned()),
        ];
        changed |= setting(
            ui,
            tr("Buffer"),
            tr("Read in one go. More can be faster with large files."),
            |ui| {
                Select::new(tr("Buffer"), &mut self.settings.copy.buffer_kib, &buffers)
                    .width(230.0)
                    .show(ui)
            },
        );
        let mut closes = vec![
            (0u32, tr("Never").to_owned()),
            (2, tr("After 2 s").to_owned()),
            (4, tr("After 4 s").to_owned()),
            (8, tr("After 8 s").to_owned()),
            (15, tr("After 15 s").to_owned()),
        ];
        let current = self.settings.copy.auto_close_secs;
        if !closes.iter().any(|(secs, _)| *secs == current) {
            closes.push((current, trf!("After {current} s", current = current)));
        }
        changed |= setting(
            ui,
            tr("Close when done"),
            tr("When a copy window without errors closes by itself."),
            |ui| {
                Select::new(tr("Close when done"), &mut self.settings.copy.auto_close_secs, &closes)
                    .width(230.0)
                    .show(ui)
            },
        );
        let mut limits = vec![
            (0u32, tr("No limit").to_owned()),
            (1, tr("1 MB/s").to_owned()),
            (5, tr("5 MB/s").to_owned()),
            (10, tr("10 MB/s").to_owned()),
            (25, tr("25 MB/s").to_owned()),
            (50, tr("50 MB/s").to_owned()),
            (100, tr("100 MB/s").to_owned()),
        ];
        let current = self.settings.copy.limit_mb;
        if !limits.iter().any(|(mb, _)| *mb == current) {
            limits.push((current, format!("{current} MB/s")));
        }
        changed |= setting(
            ui,
            tr("Speed limit"),
            tr("Leaves the drive or the network free for other things."),
            |ui| {
                Select::new(tr("Speed limit"), &mut self.settings.copy.limit_mb, &limits)
                    .width(230.0)
                    .show(ui)
            },
        );
        let turns = [
            (Turns::Auto, tr("On hard disks and USB").to_owned()),
            (Turns::Always, tr("Always").to_owned()),
            (Turns::Never, tr("Never: all at once").to_owned()),
        ];
        changed |= setting(
            ui,
            tr("One copy after another"),
            tr("Whether a new copy waits for the one that runs."),
            |ui| {
                Select::new(tr("One copy after another"), &mut self.settings.copy.turns, &turns)
                    .width(230.0)
                    .show(ui)
            },
        );
        let mut at_once = vec![(0u32, tr("What suits each drive").to_owned())];
        at_once.extend([1u32, 2, 4, 8, 16].map(|n| (n, n.to_string())));
        changed |= setting(
            ui,
            tr("Small files at once"),
            tr("How many small files are copied at the same time."),
            |ui| {
                Select::new(tr("Small files at once"), &mut self.settings.copy.at_once, &at_once)
                    .width(230.0)
                    .show(ui)
            },
        );
        let retries = [
            (0u32, tr("Don't retry").to_owned()),
            (1, tr("Once").to_owned()),
            (3, tr("3 times").to_owned()),
            (5, tr("5 times").to_owned()),
        ];
        changed |= setting(
            ui,
            tr("Retry on errors"),
            tr("How many times a file that failed is tried again."),
            |ui| {
                Select::new(tr("Retry on errors"), &mut self.settings.copy.retries, &retries)
                    .width(230.0)
                    .show(ui)
            },
        );
        changed |= ui
            .checkbox(
                &mut self.settings.copy.resume,
                tr("Continue interrupted copies where they stopped"),
            )
            .on_hover_text(tr(
                "A file that failed keeps its partial copy; copying it again continues it",
            ))
            .changed();
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Devices & servers")).strong());
        changed |= ui
            .checkbox(
                &mut self.settings.notify_devices,
                tr("Tell me when a drive is plugged in"),
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.discover_servers,
                tr("Show servers on this network in My PC"),
            )
            .on_hover_text(tr(
                "Looks for computers and servers that announce themselves (WS-Discovery, and mDNS on Linux)",
            ))
            .changed();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Give up connecting after"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.remote_timeout_secs)
                        .range(5..=120)
                        .suffix(" s"),
                )
                .changed();
        });
        ui.label(
            RichText::new(tr(
                "Files are written to a temporary .ferret-part file and renamed when complete. \
                 Failed files are logged and the rest of the batch continues. A window that \
                 finished without errors closes by itself; pointing at it keeps it open.",
            ))
            .size(crate::fonts::size(ui.ctx(), 11.5))
            .color(t.text_muted),
        );
        if changed {
            self.save_settings();
        }
    }

    /// Toolbar buttons, status bar segments and sidebar sections to show.
    fn layout_section(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        folded(ui, tr("Toolbar"), |ui| changed |= self.toolbar_editor(ui));
        folded(ui, tr("Right-click menu"), |ui| changed |= self.menu_editor(ui));
        if ferret_core::shell_menu::CAN {
            changed |= switch_grid(
                ui,
                &mut [(
                    &mut self.settings.other_programs_menu,
                    tr("Other programs in the right-click menu (7-Zip, editors, cloud drives)"),
                )],
            );
        }
        heading(ui, tr("Status bar"));
        let sb = &mut self.settings.status_bar;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sb.item_count, tr("Item count")),
                (&mut sb.selection, tr("Selection size")),
                (&mut sb.free_space, tr("Free space")),
                (&mut sb.clipboard, tr("Clipboard")),
                (&mut sb.transfers, tr("Transfer progress")),
                (&mut sb.hints, tr("Shortcut hints")),
            ],
        );
        ui.add_space(6.0);
        heading(ui, tr("Sidebar sections"));
        let sec = &mut self.settings.sidebar_sections;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sec.starred, tr("Starred")),
                (&mut sec.devices, tr("Devices")),
                (&mut sec.servers, tr("Servers")),
                (&mut sec.frequent, tr("Frequent folders")),
                (&mut sec.tree, tr("Folder tree")),
                (&mut self.settings.vertical_tabs, tr("Tabs, one above the other")),
            ],
        );
        if Button::new(tr("Reset layout"))
            .size(Size::Sm)
            .variant(ButtonVariant::Ghost)
            .show(ui)
            .clicked()
        {
            self.settings.toolbar = Default::default();
            self.settings.toolbar_order.clear();
            self.settings.toolbar_extra.clear();
            self.settings.section_order.clear();
            self.settings.collapsed_sections.clear();
            self.settings.status_bar = Default::default();
            self.settings.sidebar_sections = Default::default();
            changed = true;
        }
        ui.add_space(8.0);
        changed
    }

    /// Pick a familiar behavior; the exact changes are listed before they are applied.
    fn presets_section(&mut self, ui: &mut egui::Ui) {
        use ferret_core::presets::Preset;
        let ctx = ui.ctx().clone();
        let id = egui::Id::unique("preset-pending");
        let pending: Option<usize> = ctx.data(|d| d.get_temp(id));
        heading(ui, tr("Behavior preset"));
        ui.horizontal_wrapped(|ui| {
            for (i, preset) in Preset::ALL.iter().enumerate() {
                if Button::new(preset.label())
                    .size(Size::Sm)
                    .variant(if pending == Some(i) {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .show(ui)
                    .on_hover_text(preset.blurb())
                    .clicked()
                {
                    ctx.data_mut(|d| d.insert_temp(id, i));
                }
            }
        });
        if let Some(preset) = pending.and_then(|i| Preset::ALL.get(i).copied()) {
            let lines = preset.diff(&self.settings);
            ui.label(preset.blurb());
            if lines.is_empty() {
                ui.label(tr("Nothing would change: your settings already match."));
            }
            for line in &lines {
                ui.label(RichText::new(format!("• {line}")).font(crate::fonts::monospace(ui.ctx(), 12.0)));
            }
            ui.horizontal_wrapped(|ui| {
                if Button::new(tr("Apply")).size(Size::Sm).show(ui).clicked() {
                    preset.apply(&mut self.settings);
                    self.apply_appearance(&ctx);
                    self.save_settings();
                    self.toasts.success(trf!("Applied \"{what}\"", what = preset.label()));
                    ctx.data_mut(|d| d.remove::<usize>(id));
                }
                if Button::new(tr("Cancel"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    ctx.data_mut(|d| d.remove::<usize>(id));
                }
            });
        }
        ui.add_space(8.0);
    }

    /// The language, by its own name: whoever cannot read the interface finds it.
    pub(crate) fn language_section(&mut self, ui: &mut egui::Ui) {
        use ferret_core::i18n::Language;
        let mut options = vec![(String::new(), tr("The system's").to_owned())];
        options.extend(Language::ALL.map(|l| (l.code().to_owned(), l.name().to_owned())));
        let mut at = options
            .iter()
            .position(|(c, _)| *c == self.settings.language)
            .unwrap_or(0);
        let names: Vec<(usize, String)> = options.iter().map(|(_, n)| n.clone()).enumerate().collect();
        let label = if tr("Language") == "Language" {
            tr("Language")
        } else {
            tr("Language (language)")
        };
        let shown = setting(ui, label, "", |ui| {
            ui.scope(|ui| Select::new(label, &mut at, &names).width(230.0).show(ui))
        });
        crate::preferences::spotlight(ui, &shown.response, tr("Language"));
        if shown.inner
            && let Some((code, _)) = options.get(at)
        {
            self.settings.language.clone_from(code);
            self.apply_language();
            self.save_settings();
        }
        ui.add_space(8.0);
    }

    pub(super) fn page_general(&mut self, ui: &mut egui::Ui) {
        Label::new(tr("General")).strong().show(ui);
        ui.add_space(6.0);
        self.language_section(ui);
        let all = self.settings.advanced_settings;
        let mut changed = false;
        heading(ui, tr("Files and views"));
        let mut hidden = self.settings.show_hidden;
        if switch_grid(ui, &mut [(&mut hidden, tr("Show hidden files"))]) {
            self.handle(&ui.ctx().clone(), crate::commands::Command::ToggleHidden);
        }
        if !self.settings.hidden_items.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(trf!(
                    "Hidden by you in Ferret: {what}",
                    what = ferret_core::format::items(self.settings.hidden_items.len() as u64)
                ));
                if Button::new(tr("Stop Hiding Them"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    let all = self.settings.hidden_items.iter().cloned().collect();
                    self.handle(&ui.ctx().clone(), crate::commands::Command::SetHidden(all, false));
                }
            });
        }
        changed |= switch_grid(ui, &mut [(&mut self.settings.show_preview, tr("Show the previewer"))]);
        if all {
            changed |= switch_grid(
                ui,
                &mut [
                    (&mut self.settings.list_zebra, tr("Alternate row shading in List view")),
                    (&mut self.settings.list_dividers, tr("Row dividers in List view")),
                ],
            );
            let offered = self.offered_columns();
            if !offered.is_empty() {
                ui.label(tr("Columns of the plugins in List view"));
                ui.horizontal_wrapped(|ui| {
                    for column in offered {
                        let mut on = self.settings.extra_columns.iter().any(|c| c.id == column.id);
                        let title = format!("{} ({})", column.title, column.plugin);
                        if ui.checkbox(&mut on, title).changed() {
                            self.toggle_column(column.id);
                        }
                    }
                });
            }
        }
        let views = [
            (ViewMode::List, tr("List").to_owned()),
            (ViewMode::Grid, tr("Grid").to_owned()),
            (ViewMode::Columns, tr("Columns").to_owned()),
            (ViewMode::Photos, tr("Photos").to_owned()),
        ];
        changed |= setting(
            ui,
            tr("Default view"),
            tr("How a folder that was never changed is shown."),
            |ui| {
                Select::new(tr("Default view"), &mut self.settings.view, &views)
                    .width(230.0)
                    .show(ui)
            },
        );
        let keys = [
            (SortKey::Name, tr("Name").to_owned()),
            (SortKey::Size, tr("Size").to_owned()),
            (SortKey::Modified, tr("Modified").to_owned()),
            (SortKey::Kind, tr("Kind").to_owned()),
        ];
        changed |= setting(ui, tr("Default order"), tr("By what its files are ordered."), |ui| {
            Select::new(tr("Default order"), &mut self.settings.sort_key, &keys)
                .width(230.0)
                .show(ui)
        });
        let ways = [
            (SortDir::Asc, tr("Ascending").to_owned()),
            (SortDir::Desc, tr("Descending").to_owned()),
        ];
        changed |= setting(ui, tr("Order direction"), "", |ui| {
            Select::new(tr("Order direction"), &mut self.settings.sort_dir, &ways)
                .width(230.0)
                .show(ui)
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!(
                "{n} folders remember their own view.",
                n = self.remembered_folders()
            ));
            if Button::new(tr("Forget"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings.folder_views.clear();
                self.settings.folder_view_inherit.clear();
                self.settings.folder_sorts.clear();
                self.settings.folder_columns.clear();
                self.settings.folder_groups.clear();
                changed = true;
            }
        });
        ui.add_space(10.0);
        self.presets_section(ui);
        if all {
            heading(ui, tr("Window"));
            changed |= self.layout_section(ui);
            folded(ui, tr("Layouts"), |ui| self.layouts_section(ui));
        }
        if all {
            changed |= self.media_section(ui);
            changed |= self.usage_section(ui);
        }
        if let Some(path) = self.config_dir.as_ref().map(|d| d.join("settings.toml")) {
            ui.label(RichText::new(path.display().to_string()).font(crate::fonts::monospace(ui.ctx(), 11.0)));
        }
        ui.add_space(10.0);
        heading(ui, tr("Updates"));
        changed |= switch_grid(
            ui,
            &mut [
                (&mut self.settings.updates.enabled, tr("Enable update checks")),
                (
                    &mut self.settings.updates.auto,
                    tr("Download updates automatically in the background"),
                ),
            ],
        );
        if let Ok(exe) = crate::updater::current_exe_path()
            && crate::updater::safety::backup_of(&exe).is_file()
            && ui
                .button(tr("Go Back to the Previous Version"))
                .on_hover_text(tr(
                    "Puts back the version this one replaced; it opens on the next start",
                ))
                .clicked()
        {
            let result = crate::updater::safety::rollback(&exe);
            self.toast_result(result.map(|()| tr("The previous version opens the next time you start Ferret.").into()));
        }
        if Button::new(tr("Check for Updates"))
            .size(Size::Sm)
            .variant(ButtonVariant::Secondary)
            .show(ui)
            .clicked()
        {
            self.check_for_updates();
        }
        if self.settings.advanced_settings {
            ui.add_space(10.0);
            self.index_section(ui);
        }
        self.transfer_section(ui);
        if changed {
            self.save_settings();
        }
    }

    /// Disk usage reports: exclusions and what counts as an old file.
    fn usage_section(&mut self, ui: &mut egui::Ui) -> bool {
        let t = theme::current(ui.ctx());
        let mut changed = false;
        ui.add_space(10.0);
        heading(ui, tr("Disk usage"));
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.scan_one_filesystem,
                tr("Reports stay on one drive (skip other mounted drives)"),
            )],
        );
        ui.label(tr("Leave out of reports, one per line (name, *.pattern or /path):"));
        let id = egui::Id::unique("scan-exclude-text");
        let mut text = ui
            .ctx()
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| self.settings.scan_exclude.join("\n"));
        let r = ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_rows(3)
                .hint_text("node_modules\n*.iso\n~/VirtualBox VMs")
                .desired_width(360.0),
        );
        if r.changed() {
            self.settings.scan_exclude = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect();
            changed = true;
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, text));
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.scan_exclude_sizes,
                tr("Leave them out of folder sizes and the disk usage map too"),
            )],
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Old files: unused for"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_months)
                        .range(1..=120)
                        .suffix(tr(" months")),
                )
                .changed();
            ui.label(tr("and at least"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_min_mb)
                        .range(0..=100_000)
                        .suffix(" MB"),
                )
                .changed();
        });
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.cleanup_tools,
                tr("Clean Up in the File menu: duplicates, caches and empty folders"),
            )],
        );
        ui.add_enabled_ui(self.settings.cleanup_tools, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Remind me to clean up every"));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut self.settings.cleanup_reminder_days)
                            .range(0..=365)
                            .suffix(tr(" days")),
                    )
                    .on_hover_text(tr("0 turns the reminder off"))
                    .changed();
            })
        });
        ui.label(
            RichText::new(tr(
                "Open a report from the Map view's list button or the palette (Usage Report).",
            ))
            .color(t.text_muted)
            .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
        changed
    }

    /// Pictures & video: gallery, saved thumbnails, slideshow, ffmpeg status.
    fn media_section(&mut self, ui: &mut egui::Ui) -> bool {
        let t = theme::current(ui.ctx());
        let mut changed = false;
        ui.add_space(10.0);
        heading(ui, tr("Pictures & video"));
        if switch_grid(
            ui,
            &mut [(&mut self.settings.gallery, tr("Gallery: large thumbnails in Grid view"))],
        ) {
            changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Saved thumbnails up to"));
            let r = ui.add(
                egui::DragValue::new(&mut self.settings.thumb_cache_mb)
                    .range(0..=8192)
                    .speed(16)
                    .suffix(" MB"),
            );
            if r.changed() {
                self.thumbs.set_disk_limit(self.settings.thumb_cache_mb);
                changed = true;
            }
            // Measured at most every two seconds: the folder may hold thousands of files.
            let id = egui::Id::unique("thumb-disk-size");
            let now = ui.input(|i| i.time);
            let used = match ui.ctx().data(|d| d.get_temp::<(f64, u64)>(id)) {
                Some((at, bytes)) if now - at < 2.0 => bytes,
                _ => {
                    let bytes = self.thumbs.disk_size();
                    ui.ctx().data_mut(|d| d.insert_temp(id, (now, bytes)));
                    bytes
                }
            };
            ui.label(RichText::new(trf!("({size} used)", size = ferret_core::format::size(used))).color(t.text_muted));
            if Button::new(tr("Clear"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                match self.thumbs.clear_disk() {
                    Ok(()) => self.toasts.success(tr("Saved thumbnails cleared")),
                    Err(e) => self.toasts.error(trf!("Cannot clear thumbnails: {e}", e = e)),
                };
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Slideshow: each picture for"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.slideshow_secs)
                        .range(1..=60)
                        .suffix(" s"),
                )
                .changed();
        });
        let (msg, color) = if ferret_core::media::has_tool("ffmpeg") {
            (
                tr("ffmpeg found: video thumbnails, HEIC / AVIF and media details are on."),
                t.text_muted,
            )
        } else {
            (
                tr("Install ffmpeg for video thumbnails, HEIC / AVIF and media details."),
                t.warning,
            )
        };
        ui.label(RichText::new(msg).color(color).size(crate::fonts::size(ui.ctx(), 11.5)));
        changed
    }

    /// The places with a view, an order or a grouping of their own.
    fn remembered_folders(&self) -> usize {
        let s = &self.settings;
        let mut places: std::collections::BTreeSet<&String> = s.folder_views.keys().collect();
        places.extend(s.folder_sorts.keys());
        places.extend(s.folder_groups.keys());
        places.len()
    }
}
