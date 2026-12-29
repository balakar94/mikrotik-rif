//! Settings screen: theme, language, updates and About.
//!
//! Shown as a centred modal (`egui::Modal`) so it can be opened from any stage
//! without unmounting the workspace behind it. The updater's own state machine
//! lives in `super::update_ui`; this module only presents it. Theme and
//! language preferences are persisted through eframe storage (see
//! [`Viewer::restore_prefs`]).

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use eframe::egui::{self, Align, Color32, Layout, RichText, ThemePreference};
use fluent_bundle::FluentArgs;

use crate::i18n;
use crate::theme::{self, Palette};

use super::{LANGUAGE_KEY, THEME_KEY, Viewer};

/// Which tab the settings modal is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    /// Theme and language.
    General,
    /// Version, build hash and the update check.
    Updates,
    /// Version, copyright, repository link and credits.
    About,
}

/// What a click in the Updates tab asked for; applied after drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateAction {
    /// Start a manual check.
    Check,
    /// Download the offered release.
    Install,
    /// Hand the verified installer to the operating system.
    Launch,
    /// Never offer this release again.
    Skip,
    /// Open the releases page in a browser.
    OpenPage,
}

/// Visual weight of a settings action button.
#[derive(Clone, Copy)]
enum ActionStyle {
    /// Filled accent button for the primary action of a section.
    Primary,
    /// Outlined surface button for secondary actions.
    Secondary,
}

/// A subtle themed separator instead of egui's default high-contrast line.
fn separator(ui: &mut egui::Ui, palette: &Palette) {
    let previous = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, palette.card_hover);
    ui.separator();
    ui.visuals_mut().widgets.noninteractive.bg_stroke = previous;
}

/// A full-width rounded settings card.
///
/// Cards group related controls behind one surface so the settings modal reads
/// as a small stack of sections instead of one dense column of widgets.
fn card<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let inner_width = (ui.available_width() - 32.0).max(120.0);
    let frame = egui::Frame::NONE
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0, palette.card_hover))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(16, 14));
    frame
        .show(ui, |ui| {
            ui.set_width(inner_width);
            add_contents(ui)
        })
        .inner
}

/// Draw an action button with a consistent size and palette-aware states.
fn action_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    style: ActionStyle,
    enabled: bool,
) -> bool {
    let (fill, hover, text, stroke) = match style {
        ActionStyle::Primary => (
            palette.accent,
            palette.accent.linear_multiply(0.92),
            palette.on_accent,
            palette.accent,
        ),
        ActionStyle::Secondary => (
            palette.panel,
            palette.card_hover,
            palette.text,
            palette.card_hover,
        ),
    };
    let text = if enabled { text } else { palette.muted };
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0, stroke);
            widget.fg_stroke = egui::Stroke::new(1.0, text);
        }
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.active.weak_bg_fill = hover;
        visuals.widgets.active.bg_fill = hover;
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).size(13.5))
                .corner_radius(9.0)
                .min_size(egui::vec2(0.0, 34.0)),
        )
    })
    .inner
    .clicked()
}

/// Draw one option of a segmented control.
fn choice_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    selected: bool,
    width: f32,
) -> bool {
    let fill = if selected {
        palette.accent
    } else {
        palette.panel
    };
    let hover = if selected {
        palette.accent
    } else {
        palette.card_hover
    };
    let text = if selected {
        palette.on_accent
    } else {
        palette.text
    };
    let stroke = if selected {
        palette.accent
    } else {
        palette.card_hover
    };
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0, stroke);
            widget.fg_stroke = egui::Stroke::new(1.0, text);
        }
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.active.weak_bg_fill = hover;
        visuals.widgets.active.bg_fill = hover;
        // `Button::selected` styles itself from the selection colours.
        visuals.selection.bg_fill = palette.accent;
        visuals.selection.stroke = egui::Stroke::new(1.0, palette.on_accent);
        ui.add_sized(
            egui::vec2(width, 36.0),
            egui::Button::new(RichText::new(label).size(13.5))
                .corner_radius(9.0)
                .selected(selected)
                .frame(true),
        )
    })
    .inner
    .clicked()
}

/// Draw one destination in the settings sidebar.
fn nav_button(ui: &mut egui::Ui, palette: &Palette, label: &str, selected: bool) -> egui::Response {
    let text = if selected {
        palette.on_accent
    } else {
        palette.text
    };
    let fill = if selected {
        palette.accent
    } else {
        Color32::TRANSPARENT
    };
    let hover = if selected {
        palette.accent
    } else {
        palette.card_hover
    };
    let stroke = if selected {
        palette.accent
    } else {
        Color32::TRANSPARENT
    };
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0, stroke);
            widget.fg_stroke = egui::Stroke::new(1.0, text);
        }
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.active.weak_bg_fill = hover;
        visuals.widgets.active.bg_fill = hover;
        visuals.selection.bg_fill = palette.accent;
        visuals.selection.stroke = egui::Stroke::new(1.0, palette.on_accent);
        ui.add_sized(
            egui::vec2(ui.available_width(), 36.0),
            egui::Button::new(RichText::new(label).size(13.5))
                .corner_radius(9.0)
                .selected(selected)
                .frame(true),
        )
    })
    .inner
}

/// Draw a compact on/off switch with checkbox accessibility semantics.
fn toggle_switch(ui: &mut egui::Ui, palette: &Palette, value: &mut bool, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(44.0, 24.0), egui::Sense::click());
    let changed = if response.clicked()
        || (response.has_focus()
            && ui.input(|input| {
                input.key_pressed(egui::Key::Space) || input.key_pressed(egui::Key::Enter)
            })) {
        *value = !*value;
        true
    } else {
        false
    };
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let track = if *value {
        palette.accent
    } else if response.hovered() {
        palette.muted
    } else {
        palette.card_hover
    };
    let painter = ui.painter();
    let radius = rect.height() * 0.5;
    painter.rect_filled(rect, radius, track);
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            egui::Stroke::new(2.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    let knob_radius = 8.0;
    let knob_x = if *value {
        rect.right() - 4.0 - knob_radius
    } else {
        rect.left() + 4.0 + knob_radius
    };
    painter.circle_filled(
        egui::pos2(knob_x, rect.center().y),
        knob_radius,
        palette.panel,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, true, *value, label.to_owned())
    });
    changed
}

/// Storage token for a theme preference.
pub(crate) const fn theme_storage_key(pref: ThemePreference) -> &'static str {
    match pref {
        ThemePreference::Dark => "dark",
        ThemePreference::Light => "light",
        ThemePreference::System => "system",
    }
}

/// Parse a stored theme preference; anything unknown means "follow system".
fn theme_from_storage(value: &str) -> ThemePreference {
    match value {
        "dark" => ThemePreference::Dark,
        "light" => ThemePreference::Light,
        _ => ThemePreference::System,
    }
}

/// Draw the settings gear, with a badge when an update is available.
pub(crate) fn gear_button(ui: &mut egui::Ui, palette: &Palette, badge: bool, hint: &str) -> bool {
    crate::icons::icon_button_ext(
        ui,
        palette,
        crate::icons::Glyph::Gear,
        false,
        true,
        hint,
        badge,
    )
}

impl Viewer {
    /// Restore persisted theme and language, applying the theme immediately.
    pub(crate) fn restore_prefs(
        &mut self,
        storage: Option<&dyn eframe::Storage>,
        ctx: &egui::Context,
    ) {
        self.restore_update_prefs(storage);
        let Some(storage) = storage else {
            return;
        };
        if let Some(value) = storage.get_string(THEME_KEY) {
            self.theme_pref = theme_from_storage(&value);
            ctx.set_theme(self.theme_pref);
        }
        if let Some(value) = storage.get_string(LANGUAGE_KEY)
            && !value.is_empty()
        {
            self.i18n.set_language(&value);
            self.language = value;
        }
    }

    /// Switch the interface language; an empty tag follows the system locale.
    pub(crate) fn choose_language(&mut self, tag: &str) {
        if tag.is_empty() {
            self.language.clear();
            self.i18n = i18n::I18n::detected();
        } else {
            tag.clone_into(&mut self.language);
            self.i18n.set_language(tag);
        }
    }

    /// Tooltip for the settings gear, mentioning a pending update when there is
    /// one.
    pub(crate) fn settings_hint(&self) -> String {
        match self.updater.version() {
            Some(version) if self.updater.available() => {
                let mut args = FluentArgs::new();
                args.set("version", version.to_owned());
                self.i18n.render("button-settings-update", &args)
            }
            _ => self.i18n.text("button-settings"),
        }
    }

    /// Floating gear used on the screens that have no header of their own.
    pub(crate) fn settings_access(&mut self, ctx: &egui::Context) {
        let palette = theme::current(ctx);
        let hint = self.settings_hint();
        let badge = self.updater.available();
        let mut clicked = false;
        egui::Area::new(egui::Id::unique("settings-access"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 10.0))
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                clicked = gear_button(ui, &palette, badge, &hint);
            });
        if clicked {
            self.settings = Some(SettingsTab::General);
        }
    }

    /// Render the settings modal for this frame.
    #[allow(
        clippy::too_many_lines,
        reason = "the sidebar and content layout read more clearly in one place"
    )]
    pub(crate) fn settings_modal(&mut self, ctx: &egui::Context) {
        let Some(mut tab) = self.settings else {
            return;
        };
        let palette = theme::current(ctx);
        let title = self.i18n.text("settings-title");
        let close_hint = self.i18n.text("settings-close");
        let tab_general = self.i18n.text("settings-tab-general");
        let tab_updates = self.i18n.text("settings-tab-updates");
        let tab_about = self.i18n.text("settings-tab-about");

        let available = ctx.content_rect();
        let width = (available.width() - 72.0).clamp(460.0, 720.0);
        let body_height = (available.height() - 150.0).clamp(280.0, 560.0);
        let sidebar_width = 166.0;
        let content_width = (width - sidebar_width - 29.0).max(180.0);
        let frame = egui::Frame::NONE
            .fill(palette.panel)
            .stroke(egui::Stroke::new(1.0, palette.card_hover))
            .corner_radius(16.0)
            .inner_margin(egui::Margin::same(18));

        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("settings-modal"))
            // Same black 45% scrim in both themes.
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

                let mut active_nav: Option<egui::Response> = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(sidebar_width, body_height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(sidebar_width);
                            let general =
                                nav_button(ui, &palette, &tab_general, tab == SettingsTab::General);
                            if general.clicked() {
                                tab = SettingsTab::General;
                            }
                            if tab == SettingsTab::General {
                                active_nav = Some(general);
                            }
                            ui.add_space(4.0);
                            let updates =
                                nav_button(ui, &palette, &tab_updates, tab == SettingsTab::Updates);
                            if updates.clicked() {
                                tab = SettingsTab::Updates;
                            }
                            if tab == SettingsTab::Updates {
                                active_nav = Some(updates);
                            }
                            ui.add_space(4.0);
                            let about =
                                nav_button(ui, &palette, &tab_about, tab == SettingsTab::About);
                            if about.clicked() {
                                tab = SettingsTab::About;
                            }
                            if tab == SettingsTab::About {
                                active_nav = Some(about);
                            }
                        },
                    );
                    ui.add_space(12.0);
                    separator(ui, &palette);
                    ui.add_space(16.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, body_height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(content_width);
                            // The outer horizontal zeroed item spacing so the
                            // sidebar/separator gaps are exact; restore the
                            // normal horizontal rhythm inside the content pane.
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let heading = match tab {
                                SettingsTab::General => &tab_general,
                                SettingsTab::Updates => &tab_updates,
                                SettingsTab::About => &tab_about,
                            };
                            ui.label(
                                RichText::new(heading)
                                    .size(17.0)
                                    .strong()
                                    .color(palette.text),
                            );
                            ui.add_space(12.0);
                            egui::ScrollArea::vertical()
                                .id_salt("settings-content")
                                .max_height((body_height - 32.0).max(120.0))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(content_width);
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    match tab {
                                        SettingsTab::General => {
                                            self.general_tab(ui, &palette, ctx);
                                        }
                                        SettingsTab::Updates => {
                                            self.updates_tab(ui, &palette, ctx);
                                        }
                                        SettingsTab::About => {
                                            self.about_tab(ui, &palette, ctx);
                                        }
                                    }
                                });
                        },
                    );
                });

                // Give the modal keyboard focus the first time it opens, so Tab
                // and the arrow keys reach its contents without a mouse click.
                if ctx.memory(|memory| memory.focused().is_none())
                    && let Some(response) = active_nav
                {
                    response.request_focus();
                }
            });

        self.settings = if close || response.should_close() {
            None
        } else {
            Some(tab)
        };
    }

    /// Theme and language controls.
    fn general_tab(&mut self, ui: &mut egui::Ui, palette: &Palette, ctx: &egui::Context) {
        let theme_label = self.i18n.text("settings-theme");
        let system = self.i18n.text("theme-system");
        let light = self.i18n.text("theme-light");
        let dark = self.i18n.text("theme-dark");
        let language_label = self.i18n.text("settings-language");
        let system_language = self.i18n.text("settings-language-system");

        ui.add_space(2.0);
        card(ui, palette, |ui| {
            ui.label(
                RichText::new(&theme_label)
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(10.0);
            let gap = 8.0;
            let width = ((ui.available_width() - gap * 2.0) / 3.0).max(64.0);
            // A local copy so a change can be applied to the context in the
            // same frame instead of one frame late.
            let mut theme = self.theme_pref;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if choice_button(
                    ui,
                    palette,
                    &system,
                    theme == ThemePreference::System,
                    width,
                ) {
                    theme = ThemePreference::System;
                }
                if choice_button(ui, palette, &light, theme == ThemePreference::Light, width) {
                    theme = ThemePreference::Light;
                }
                if choice_button(ui, palette, &dark, theme == ThemePreference::Dark, width) {
                    theme = ThemePreference::Dark;
                }
            });
            if theme != self.theme_pref {
                self.theme_pref = theme;
                ctx.set_theme(theme);
            }
        });

        ui.add_space(12.0);
        card(ui, palette, |ui| {
            ui.label(
                RichText::new(&language_label)
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(10.0);
            let current = if self.language.is_empty() {
                system_language.clone()
            } else {
                i18n::endonym(&self.language)
            };
            let mut selected = self.language.clone();
            egui::ComboBox::from_id_salt("settings-language")
                .selected_text(current)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, String::new(), system_language.as_str());
                    for tag in i18n::shipped_languages() {
                        ui.selectable_value(&mut selected, tag.to_owned(), i18n::endonym(tag));
                    }
                });
            if selected != self.language {
                self.choose_language(&selected);
            }
        });
    }
}

mod about;
mod updates;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_storage_keys_round_trip() {
        for pref in [
            ThemePreference::System,
            ThemePreference::Light,
            ThemePreference::Dark,
        ] {
            assert_eq!(theme_from_storage(theme_storage_key(pref)), pref);
        }
    }

    #[test]
    fn unknown_stored_theme_means_system() {
        assert_eq!(theme_from_storage("nonsense"), ThemePreference::System);
        assert_eq!(theme_from_storage(""), ThemePreference::System);
    }

    #[test]
    fn bundled_github_mark_decodes_as_a_square_rgba_image() {
        let data =
            eframe::icon_data::from_png_bytes(super::about::GITHUB_MARK_PNG).expect("valid png");
        assert_eq!(data.width, 256);
        assert_eq!(data.height, 256);
        assert_eq!(data.rgba.len(), 256 * 256 * 4);
    }
}
