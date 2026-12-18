use crate::gui::root::{apply_locale, AceApp};
use crate::gui::state::ModalState;
use crate::gui::theme::apply_theme;
use crate::i18n::{persist_language_setting, Locale};
use ace_core::ThemeMode;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self._modal_subscriptions.clear();
        self.modal = Some(ModalState::Settings {
            limit_results: ace_store::load_settings()
                .unwrap_or_default()
                .table
                .limit_results,
            table_row_limit: None,
            error: None,
            saved: false,
        });
        cx.notify();
    }

    pub(crate) fn save_table_row_limit(&mut self, cx: &mut Context<Self>) {
        let Some(ModalState::Settings {
            limit_results,
            table_row_limit: Some(input),
            error,
            saved,
        }) = &mut self.modal
        else {
            return;
        };
        *saved = false;
        let value = input.read(cx).value().to_string();
        let limit = value
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|limit| *limit > 0);
        match limit {
            Some(limit) => {
                let result = ace_store::load_settings().and_then(|mut settings| {
                    settings.table.limit_results = *limit_results;
                    settings.table.rows_per_page = limit;
                    ace_store::save_settings(&settings)
                });
                match result {
                    Ok(()) => {
                        *error = None;
                        *saved = true;
                    }
                    Err(err) => *error = Some(err.to_string()),
                }
            }
            None => {
                *error = Some(crate::i18n::t_str(crate::i18n::Msg::TableRowLimitInvalid).into())
            }
        }
        cx.notify();
    }

    pub(crate) fn apply_theme_mode(
        &mut self,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = persist_theme_mode(mode) {
            tracing::warn!("failed to save theme: {err}");
        }
        let dark = dark_for_mode(mode, window);
        self.dark_mode = dark;
        apply_theme(dark, Some(window), cx);
        cx.notify();
    }

    pub(crate) fn apply_language_choice(&mut self, setting: &str, cx: &mut Context<Self>) {
        persist_language_setting(setting);
        // Rebuild menus and placeholders to match the active locale.
        apply_locale_without_overwriting(setting, cx);
        cx.notify();
    }

    pub(crate) fn set_check_for_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match ace_store::load_settings() {
            Ok(mut settings) => {
                settings.general.check_for_updates = enabled;
                if let Err(err) = ace_store::save_settings(&settings) {
                    tracing::warn!("failed to save update preference: {err}");
                }
            }
            Err(err) => tracing::warn!("failed to load settings: {err}"),
        }
        if let Some(updater) = ace_update::Updater::global() {
            updater.set_auto_check(enabled);
        }
        cx.notify();
    }

    pub(crate) fn install_ready_update(&mut self, cx: &mut Context<Self>) {
        if let Some(updater) = ace_update::Updater::global() {
            if let Err(err) = updater.install() {
                tracing::error!("failed to install update: {err}");
            }
        }
        cx.notify();
    }

    pub(crate) fn save_query_editor_height(&mut self, height: f32) {
        let clamped = ace_core::clamp_query_editor_height(height);
        if (self.query_editor_height - clamped).abs() < 0.5 {
            return;
        }
        self.query_editor_height = clamped;
        if let Err(err) = persist_query_editor_height(clamped) {
            tracing::warn!("failed to save query editor height: {err}");
        }
    }
}

fn apply_locale_without_overwriting(setting: &str, cx: &mut App) {
    // apply_locale persists an explicit Locale id. Settings may also store
    // "system", so activate first, then write the raw setting again.
    let locale = Locale::resolve(setting, &crate::i18n::system_locale_tag());
    apply_locale(locale, cx);
    persist_language_setting(setting);
}

pub(crate) fn persist_theme_mode(mode: ThemeMode) -> ace_core::AceResult<()> {
    let mut settings = ace_store::load_settings()?;
    settings.appearance.theme_mode = mode;
    ace_store::save_settings(&settings)
}

pub(crate) fn dark_for_mode(mode: ThemeMode, window: &Window) -> bool {
    match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

pub(crate) fn load_theme_mode() -> ThemeMode {
    ace_store::load_settings()
        .map(|s| s.appearance.theme_mode)
        .unwrap_or_default()
}

pub(crate) fn load_query_editor_height() -> f32 {
    ace_store::load_settings()
        .map(|s| s.layout.clamped_query_editor_height())
        .unwrap_or(ace_core::DEFAULT_QUERY_EDITOR_HEIGHT_PX)
}

pub(crate) fn persist_query_editor_height(height: f32) -> ace_core::AceResult<()> {
    let mut settings = ace_store::load_settings()?;
    settings.layout.query_editor_height_px = ace_core::clamp_query_editor_height(height);
    ace_store::save_settings(&settings)
}
