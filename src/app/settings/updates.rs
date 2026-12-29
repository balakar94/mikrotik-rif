//! Updates tab: running version, build hash and the update check.
//!
//! Split out of `settings.rs`; the updater state machine itself lives in
//! `crate::app::update_ui`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use eframe::egui::{self, Align, Color32, Layout, RichText};
use fluent_bundle::FluentArgs;

use crate::app::Viewer;
use crate::app::workspace::human_size_u64;
use crate::build_info;
use crate::i18n;
use crate::theme::Palette;
use crate::update;

use super::{ActionStyle, UpdateAction, action_button, card, separator, toggle_switch};

/// Repository changelog, embedded at compile time so the Updates tab can
/// show recent changes without another network round-trip.
const CHANGELOG_MD: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/CHANGELOG.md"));

impl Viewer {
    /// Version, build hash and the update check.
    #[allow(
        clippy::too_many_lines,
        reason = "the card stack reads top to bottom as one layout"
    )]
    pub(super) fn updates_tab(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        ctx: &egui::Context,
    ) {
        let mut version_args = FluentArgs::new();
        version_args.set("version", build_info::VERSION.to_owned());
        let version_label = self.i18n.render("update-current-version", &version_args);
        let mut build_args = FluentArgs::new();
        build_args.set("hash", build_info::build_hash_short());
        let build_label = self.i18n.render("update-current-build", &build_args);
        let mut tooltip_args = FluentArgs::new();
        tooltip_args.set("commit", build_info::commit_short());
        tooltip_args.set("hash", build_info::sha256_hex(build_info::GIT_COMMIT));
        let build_tooltip = self.i18n.render("update-build-tooltip", &tooltip_args);
        let auto_label = self.i18n.text("update-auto");
        let check_label = self.i18n.text("update-check");
        let retry_label = self.i18n.text("update-retry");
        let changelog_label = self.i18n.text("update-changelog");
        let changelog_hint = self.i18n.text("update-changelog-hint");
        let open_label = self.i18n.text("button-open");
        let privacy_label = self.i18n.text("update-privacy");
        let checking = self.updater.is_checking();
        let downloading = self.updater.is_downloading();
        let error_only = !checking
            && !downloading
            && self.updater.ready.is_none()
            && self.updater.error.is_some();
        let (footer_label, footer_style) = if error_only {
            (&retry_label, ActionStyle::Primary)
        } else {
            (&check_label, ActionStyle::Secondary)
        };
        let mut action = None;

        ui.add_space(2.0);
        card(ui, palette, |ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(&version_label)
                        .size(16.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&build_label)
                        .monospace()
                        .size(12.0)
                        .color(palette.muted),
                )
                .on_hover_text(build_tooltip);
            });
            ui.add_space(12.0);
            let outer_width = ui.available_width();
            egui::Frame::NONE
                .fill(palette.surface)
                .stroke(egui::Stroke::new(1.0, palette.card_hover))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width((outer_width - 24.0).max(120.0));
                    let status_action = self.update_status(ui, palette);
                    if action.is_none() {
                        action = status_action;
                    }
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if !checking && let Some(last) = self.updater.last_check {
                    let when = relative_time(&self.i18n, last, update::now_unix());
                    let mut args = FluentArgs::new();
                    args.set("when", when);
                    ui.label(
                        RichText::new(self.i18n.render("update-last-checked", &args))
                            .size(11.5)
                            .color(palette.muted),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(
                        ui,
                        palette,
                        footer_label,
                        footer_style,
                        !checking && !downloading,
                    ) {
                        action = Some(UpdateAction::Check);
                    }
                });
            });
        });

        ui.add_space(12.0);
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&auto_label)
                        .size(14.5)
                        .strong()
                        .color(palette.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    toggle_switch(ui, palette, &mut self.updater.auto, &auto_label);
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(&privacy_label)
                    .size(11.5)
                    .color(palette.muted),
            );
        });

        ui.add_space(12.0);
        card(ui, palette, |ui| {
            ui.label(
                RichText::new(&changelog_label)
                    .size(14.5)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(&changelog_hint)
                    .size(11.5)
                    .color(palette.muted),
            );
            ui.add_space(10.0);
            if action_button(ui, palette, &open_label, ActionStyle::Secondary, true) {
                toggle_changelog_window(ctx);
            }
        });

        match action {
            Some(UpdateAction::Check) => self.start_check(true),
            Some(UpdateAction::Install) => self.start_install(),
            Some(UpdateAction::Launch) => self.launch_ready(ctx),
            Some(UpdateAction::Skip) => {
                if let Some(release) = self.updater.release.take() {
                    self.updater.skipped = release.tag;
                }
                self.updater.error = None;
            }
            Some(UpdateAction::OpenPage) => {
                let _ = update::open_release_page(&update::releases_page_url());
            }
            None => {}
        }
    }

    /// The status body of the Updates tab and any action its buttons ask for.
    ///
    /// One state is shown at a time, in priority order: checking, an in-flight
    /// download, a verified installer, an error, an offered release, "up to
    /// date", or "never checked".
    #[allow(
        clippy::too_many_lines,
        reason = "one exhaustive state match keeps every updater copy in one place"
    )]
    fn update_status(&self, ui: &mut egui::Ui, palette: &Palette) -> Option<UpdateAction> {
        let downloading_label = self.i18n.text("update-downloading");
        let up_to_date_label = self.i18n.text("update-up-to-date");
        let never_checked_label = self.i18n.text("update-never-checked");
        let open_page_label = self.i18n.text("update-open-page");
        let ready_label = self.i18n.text("update-ready");
        let verified_label = self.i18n.text("update-verified");
        let skip_label = self.i18n.text("update-skip");
        let macos_hint = self.i18n.text("update-macos-hint");
        let install_label = self.install_label();
        let mut action = None;

        if self.updater.is_checking() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(self.i18n.text("update-checking"))
                        .size(13.5)
                        .color(palette.muted),
                );
            });
        } else if let Some((done, total)) = self.updater.progress {
            download_progress(ui, palette, done, total, &downloading_label);
        } else if let Some((path, _digest)) = &self.updater.ready {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            ui.label(
                RichText::new(ready_label.as_str())
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(name).size(12.0).color(palette.muted));
            ui.label(
                RichText::new(verified_label.as_str())
                    .size(12.0)
                    .color(palette.muted),
            );
            if let Some(reason) = &self.updater.error {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(reason.as_str()).color(palette.danger)).wrap(),
                );
            }
            ui.add_space(10.0);
            if action_button(ui, palette, &install_label, ActionStyle::Primary, true) {
                action = Some(UpdateAction::Launch);
            }
        } else if let Some(reason) = &self.updater.error {
            ui.add(egui::Label::new(RichText::new(reason.as_str()).color(palette.danger)).wrap());
            ui.add_space(10.0);
            if action_button(ui, palette, &open_page_label, ActionStyle::Secondary, true) {
                action = Some(UpdateAction::OpenPage);
            }
        } else if let Some(release) = &self.updater.release {
            let mut release_args = FluentArgs::new();
            release_args.set("version", release.tag.as_str());
            let headline = self.i18n.render("update-available", &release_args);
            ui.label(
                RichText::new(headline)
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if action_button(ui, palette, &install_label, ActionStyle::Primary, true) {
                    action = Some(UpdateAction::Install);
                }
                if action_button(ui, palette, &skip_label, ActionStyle::Secondary, true) {
                    action = Some(UpdateAction::Skip);
                }
            });
            if cfg!(target_os = "macos") {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(macos_hint.as_str())
                        .size(12.0)
                        .color(palette.muted),
                );
            }
        } else if self.updater.up_to_date == Some(true) {
            ui.horizontal(|ui| {
                status_dot(ui, palette.accent);
                ui.label(
                    RichText::new(up_to_date_label.as_str())
                        .size(13.5)
                        .strong()
                        .color(palette.text),
                );
            });
        } else if self.updater.last_check.is_none() {
            ui.horizontal(|ui| {
                status_dot(ui, palette.muted);
                ui.label(
                    RichText::new(never_checked_label.as_str())
                        .size(13.5)
                        .color(palette.muted),
                );
            });
        }
        action
    }

    /// Bundled changelog ("What's new") in a centred modal, newest first.
    ///
    /// Rendered every frame from [`Viewer::overlays`], not from the settings
    /// tab, so closing settings leaves it open. A modal keeps it centred over
    /// the settings dialog instead of floating as a detached window. The file
    /// is embedded at compile time: no network, always available. Visibility
    /// lives in egui temp memory, so no `Viewer` field is needed.
    pub(crate) fn changelog_window(&self, ctx: &egui::Context) {
        let state = egui::Id::unique("changelog-window");
        let open = ctx.memory(|memory| memory.data.get_temp::<bool>(state).unwrap_or(false));
        if !open {
            return;
        }
        let palette = crate::theme::current(ctx);
        let title = self.i18n.text("update-changelog");
        let close_hint = self.i18n.text("settings-close");
        let available = ctx.content_rect();
        let width = (available.width() - 120.0).clamp(420.0, 620.0);
        let height = (available.height() - 160.0).clamp(260.0, 560.0);
        let frame = egui::Frame::NONE
            .fill(palette.panel)
            .stroke(egui::Stroke::new(1.0, palette.card_hover))
            .corner_radius(16.0)
            .inner_margin(egui::Margin::same(18));
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("changelog-modal"))
            .backdrop_color(Color32::from_black_alpha(115))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&title)
                            .size(18.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::icons::icon_button(
                            ui,
                            &palette,
                            crate::icons::Glyph::Close,
                            false,
                            true,
                            &close_hint,
                        ) {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);
                separator(ui, &palette);
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .id_salt("changelog-scroll")
                    .max_height((height - 48.0).max(120.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(width);
                        render_changelog(ui, &palette, CHANGELOG_MD);
                    });
            });
        if close || response.should_close() {
            ctx.memory_mut(|memory| memory.data.insert_temp(state, false));
        }
    }
    /// What the install button should say on this platform.
    ///
    /// macOS deliberately only downloads the `.dmg` (the project ships
    /// unsigned builds and never self-updates the `/Applications` bundle), so
    /// the button never promises an install there.
    fn install_label(&self) -> String {
        if cfg!(target_os = "macos") {
            self.i18n.text("update-download-dmg")
        } else {
            self.i18n.text("update-install")
        }
    }
}

/// Download progress: a labelled bar with the bytes written so far.
fn download_progress(
    ui: &mut egui::Ui,
    palette: &Palette,
    done: u64,
    total: Option<u64>,
    label: &str,
) {
    let fraction = total
        .filter(|total| *total > 0)
        .map_or(0.0, |total| (done as f32 / total as f32).clamp(0.0, 1.0));
    let detail = match total {
        Some(total) => format!("{} / {}", human_size_u64(done), human_size_u64(total)),
        None => human_size_u64(done),
    };
    ui.label(RichText::new(label).size(13.5).strong().color(palette.text));
    ui.add_space(8.0);
    ui.add(
        egui::ProgressBar::new(fraction)
            .text(detail)
            .desired_width(ui.available_width()),
    );
}

/// A small status dot used for quiet state rows such as "up to date".
fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// Open, close or refocus the bundled changelog window.
fn toggle_changelog_window(ctx: &egui::Context) {
    let id = egui::Id::unique("changelog-window");
    ctx.memory_mut(|memory| {
        let open = memory.data.get_temp::<bool>(id).unwrap_or(false);
        memory.data.insert_temp(id, !open);
    });
}

/// Human, timezone-free age of `then` (Unix seconds) relative to `now`.
fn relative_time(i18n: &i18n::I18n, then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    if seconds < 60 {
        i18n.text("time-just-now")
    } else if seconds < 3_600 {
        i18n.count("time-minutes-ago", seconds / 60)
    } else if seconds < 86_400 {
        i18n.count("time-hours-ago", seconds / 3_600)
    } else {
        i18n.count("time-days-ago", seconds / 86_400)
    }
}

/// Render the bundled changelog with the small markdown subset it uses.
///
/// Headings become sized strong labels, `- ` items become bullets, blank
/// lines become spacing; everything else is plain body copy. No external
/// markdown crate for a static file we own.
fn render_changelog(ui: &mut egui::Ui, palette: &Palette, markdown: &str) {
    for line in markdown.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            ui.add_space(4.0);
        } else if let Some(title) = line.strip_prefix("## ") {
            ui.add_space(6.0);
            ui.label(
                RichText::new(plain_markdown(title))
                    .strong()
                    .size(13.0)
                    .color(palette.text),
            );
        } else if let Some(title) = line.strip_prefix("### ") {
            ui.label(
                RichText::new(plain_markdown(title))
                    .strong()
                    .size(12.0)
                    .color(palette.text),
            );
        } else if let Some(title) = line.strip_prefix("# ") {
            ui.label(
                RichText::new(plain_markdown(title))
                    .strong()
                    .size(14.0)
                    .color(palette.text),
            );
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.label(
                RichText::new(format!("• {}", plain_markdown(item)))
                    .size(12.0)
                    .color(palette.text),
            );
        } else {
            ui.label(
                RichText::new(plain_markdown(line))
                    .size(12.0)
                    .color(palette.muted),
            );
        }
    }
}

/// Strip the inline markdown the changelog uses (`**bold**` markers and
/// `[text](url)` links) so it reads as plain interface copy.
///
/// Link text is taken from the nearest `[` before each `](`, so a stray
/// literal bracket earlier in the line is preserved instead of swallowing the
/// link that follows it. A `](` with no opener, or a link with no closing
/// `)`, is left as literal text.
fn plain_markdown(line: &str) -> String {
    let text = line.replace("**", "");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(close) = rest.find("](") {
        let Some(open) = rest[..close].rfind('[') else {
            out.push_str(&rest[..close + 2]);
            rest = &rest[close + 2..];
            continue;
        };
        let Some(rel_end) = rest[close + 2..].find(')') else {
            // Unterminated link: keep the remainder verbatim.
            break;
        };
        let end = close + 2 + rel_end;
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::plain_markdown;

    #[test]
    fn plain_markdown_strips_bold_and_links() {
        assert_eq!(
            plain_markdown("- **Fixed:** see [the notes](https://example.com/a)."),
            "- Fixed: see the notes."
        );
        assert_eq!(
            plain_markdown("[one](https://a) and [two](https://b)"),
            "one and two"
        );
    }

    #[test]
    fn plain_markdown_keeps_stray_brackets_as_text() {
        assert_eq!(plain_markdown("## [Unreleased]"), "## [Unreleased]");
        assert_eq!(
            plain_markdown("a [stray bracket and [a link](https://example.com)"),
            "a [stray bracket and a link"
        );
        assert_eq!(
            plain_markdown("a [bracket] and [a link](https://example.com)"),
            "a [bracket] and a link"
        );
        assert_eq!(
            plain_markdown("open [text](no closing paren"),
            "open [text](no closing paren"
        );
    }
}
