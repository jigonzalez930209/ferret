//! What follows the desktop or the clock: accent color, light and dark by the hour, and
//! the soft change from one theme to the next.
use crisol::egui;
use ferret_core::desktop;
use ferret_core::worker;

use crate::app::App;

const FADE: f64 = 0.25;

/// The theme of the other mode that goes with `theme` (a value of `settings.theme`).
pub fn counterpart(theme: &str, dark: bool) -> String {
    let pairs = [
        ("github-light", "github-dark"),
        ("alucard", "dracula"),
        ("alucard", "dracula-soft"),
        ("one-dark-pro-light", "one-dark-pro"),
        ("one-dark-pro-light", "one-dark-pro-darker"),
        ("github-light", "github-dark-dimmed"),
    ];
    let found = pairs.iter().find(|(l, d)| *l == theme || *d == theme);
    if let Some((light, night)) = found {
        return if !dark {
            (*light).to_owned()
        } else if theme == *light {
            (*night).to_owned()
        } else {
            theme.to_owned()
        };
    }
    let (from, to) = if dark { ("light", "dark") } else { ("dark", "light") };
    match theme.strip_suffix(from) {
        Some(stem) => format!("{stem}{to}"),
        None => if dark { "github-dark" } else { "github-light" }.to_owned(),
    }
}

impl App {
    /// Asks the desktop for its accent color.
    pub(crate) fn read_accent(&mut self) {
        self.accent_job = Some(worker::spawn("accent", self.waker.clone(), |out, _| {
            out.send(desktop::accent());
        }));
    }

    pub(crate) fn poll_look(&mut self, ctx: &egui::Context) {
        if self.settings.system_accent {
            // Again when coming back to the window: it may have been changed meanwhile.
            let came_back = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))));
            if self.accent_job.is_none() && (self.desktop_accent.is_none() || came_back) {
                self.read_accent();
            }
            let found = self.accent_job.as_ref().and_then(|job| job.drain().pop());
            if let Some(found) = found {
                // Kept while there is no accent, so it is not asked for every frame.
                if found.is_some() {
                    self.accent_job = None;
                }
                if found != self.desktop_accent {
                    self.desktop_accent = found;
                    self.apply_appearance(ctx);
                }
            }
        }
        if self.settings.theme_schedule {
            self.apply_schedule(ctx, desktop::minutes_now());
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        } else {
            self.schedule_dark = None;
        }
        self.watch_background(ctx);
        // Five seconds of a real window: after an update, this version is good.
        if self.tips_on && !self.start_confirmed && ctx.input(|i| i.time) > 5.0 {
            self.start_confirmed = true;
            if let Some(dir) = &self.config_dir {
                crate::updater::safety::started_well(dir);
            }
        }
    }

    /// Changes the theme when the other part of the day starts. In between, a theme
    /// picked by hand stays.
    pub fn apply_schedule(&mut self, ctx: &egui::Context, now: u16) {
        let s = &self.settings;
        let (Some(light), Some(dark)) = (desktop::parse_clock(&s.light_from), desktop::parse_clock(&s.dark_from))
        else {
            return;
        };
        let night = desktop::is_dark_time(now, light, dark);
        if self.schedule_dark == Some(night) {
            return;
        }
        self.schedule_dark = Some(night);
        if self.is_dark() == night {
            return;
        }
        let theme = counterpart(&self.settings.theme, night);
        self.theme.set_follow_system(ctx, false);
        match theme.strip_prefix("custom:") {
            Some(id) if self.custom_themes.iter().any(|t| t.id == id) => {
                let id = id.to_owned();
                self.set_custom_theme(ctx, &id);
            }
            _ => {
                let id = crisol::ThemeId::ALL
                    .into_iter()
                    .find(|id| id.as_setting() == theme)
                    .unwrap_or(if night {
                        crisol::ThemeId::GithubDark
                    } else {
                        crisol::ThemeId::GithubLight
                    });
                self.set_builtin_theme(ctx, id);
            }
        }
    }

    fn watch_background(&mut self, ctx: &egui::Context) {
        let now = self.theme.tokens().background;
        let before = self.last_background.replace(now);
        if let Some(before) = before
            && before != now
            && !self.theme.reduced_motion()
        {
            self.fade = Some((before, ctx.input(|i| i.time)));
        }
    }

    pub(crate) fn paint_fade(&mut self, ctx: &egui::Context) {
        let Some((color, since)) = self.fade else { return };
        let left = 1.0 - (ctx.input(|i| i.time) - since) / FADE;
        if left <= 0.0 {
            self.fade = None;
            return;
        }
        let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::unique("ferret-theme-fade"));
        ctx.layer_painter(layer)
            .rect_filled(ctx.content_rect(), 0.0, color.gamma_multiply(0.7 * left as f32));
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_the_other_mode() {
        assert_eq!(counterpart("dracula-soft", false), "alucard");
        assert_eq!(counterpart("dracula-soft", true), "dracula-soft");
        assert_eq!(counterpart("github-light", true), "github-dark");
        assert_eq!(counterpart("custom:ferret-dark", false), "custom:ferret-light");
        assert_eq!(counterpart("custom:mine", true), "github-dark");
    }
}
