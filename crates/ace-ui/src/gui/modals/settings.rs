use crate::gui::root::new_input;
use crate::gui::state::ModalState;
use crate::gui::{design::tokens, root::AceApp, theme::Palette};
use crate::i18n::{t, t_str, tf, Locale, Msg};
use ace_core::ThemeMode;
use ace_update::{UpdatePhase, UpdateStatus};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const HEADER_HEIGHT: Pixels = px(52.);

impl AceApp {
    pub(crate) fn render_settings_modal(
        &mut self,
        window: &mut Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let space = tokens().space;
        let settings = ace_store::load_settings().unwrap_or_default();
        let update = ace_update::Updater::global().map(|u| u.status());
        let language = &settings.general.language;
        let theme_mode = settings.appearance.theme_mode;
        if let Some(ModalState::Settings {
            table_row_limit, ..
        }) = &mut self.modal
        {
            if table_row_limit.is_none() {
                let input = new_input(
                    window,
                    cx,
                    settings.table.rows_per_page.to_string(),
                    "1000",
                    false,
                );
                self._modal_subscriptions.push(cx.subscribe_in(
                    &input,
                    window,
                    |this, _, event: &InputEvent, _, cx| match event {
                        InputEvent::PressEnter { .. } => this.save_table_row_limit(cx),
                        InputEvent::Change => {
                            if let Some(ModalState::Settings { error, saved, .. }) = &mut this.modal
                            {
                                *error = None;
                                *saved = false;
                            }
                            cx.notify();
                        }
                        _ => {}
                    },
                ));
                *table_row_limit = Some(input);
            }
        }
        let query = match &self.modal {
            Some(ModalState::Settings {
                limit_results,
                table_row_limit: Some(input),
                error,
                saved,
            }) => section(Msg::SettingsTables, p, |card| {
                card.child(preference_row(
                    Msg::LimitTableResults,
                    Switch::new("limit-table-results")
                        .checked(*limit_results)
                        .color(p.accent)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(ModalState::Settings {
                                limit_results,
                                saved,
                                ..
                            }) = &mut this.modal
                            {
                                *limit_results = *checked;
                                *saved = false;
                            }
                            cx.notify();
                        })),
                    p,
                ))
                .child(divider(p))
                .child(preference_row(
                    Msg::TableRowLimit,
                    h_flex()
                        .gap(space.sm)
                        .child(
                            div()
                                .w(px(108.))
                                .child(Input::new(input).small().disabled(!*limit_results)),
                        )
                        .child(
                            Button::new("save-query-row-limit")
                                .small()
                                .label(t(Msg::Save))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.save_table_row_limit(cx)),
                                ),
                        ),
                    p,
                ))
                .child(
                    div()
                        .pb(space.sm)
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(t(Msg::TableRowLimitHint)),
                )
                .when_some(error.as_ref(), |card, error| {
                    card.child(
                        div()
                            .pb(space.sm)
                            .text_xs()
                            .text_color(p.danger)
                            .child(error.clone()),
                    )
                })
                .when(*saved, |card| {
                    card.child(
                        div()
                            .pb(space.sm)
                            .text_xs()
                            .text_color(p.success)
                            .child(t(Msg::TableRowLimitSaved)),
                    )
                })
            })
            .into_any_element(),
            _ => div().into_any_element(),
        };

        let theme_choices = choices(
            "theme",
            &[
                (
                    "system",
                    t_str(Msg::ThemeSystem),
                    theme_mode == ThemeMode::System,
                ),
                (
                    "light",
                    t_str(Msg::ThemeLight),
                    theme_mode == ThemeMode::Light,
                ),
                ("dark", t_str(Msg::ThemeDark), theme_mode == ThemeMode::Dark),
            ],
            p,
            cx,
            |this, id, window, cx| {
                let mode = match id {
                    "light" => ThemeMode::Light,
                    "dark" => ThemeMode::Dark,
                    _ => ThemeMode::System,
                };
                this.apply_theme_mode(mode, window, cx);
            },
        );
        let language_choices = choices(
            "lang",
            &[
                (
                    "system",
                    t_str(Msg::LanguageSystem),
                    Locale::is_system_setting(language),
                ),
                (
                    "en",
                    Locale::English.native_name(),
                    Locale::parse_explicit(language) == Some(Locale::English),
                ),
                (
                    "zh-Hans",
                    Locale::ChineseSimplified.native_name(),
                    Locale::parse_explicit(language) == Some(Locale::ChineseSimplified),
                ),
            ],
            p,
            cx,
            |this, id, _window, cx| {
                this.apply_language_choice(id, cx);
            },
        );
        let general = section(Msg::SettingsGeneral, p, |card| {
            card.child(preference_row(Msg::SettingsTheme, theme_choices, p))
                .child(divider(p))
                .child(preference_row(Msg::SettingsLanguage, language_choices, p))
        });
        let updates = section(Msg::SettingsUpdates, p, |card| {
            card.child(preference_row(
                Msg::CheckForUpdatesAutomatically,
                Switch::new("set-auto-updates")
                    .checked(settings.general.check_for_updates)
                    .color(p.accent)
                    .accessibility_label(t(Msg::CheckForUpdatesAutomatically))
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        this.set_check_for_updates(*checked, cx);
                    })),
                p,
            ))
            .child(divider(p))
            .child(update_status_block(&settings, update.as_ref(), p, cx))
        });

        let body = v_flex()
            .w_full()
            .p(space.lg)
            .gap(space.lg)
            .max_h(window.viewport_size().height - HEADER_HEIGHT - space.xl * 2. - px(2.))
            .overflow_y_scrollbar()
            .child(general)
            .child(query)
            .child(updates)
            .child(about_section(p));

        v_flex()
            .id("settings-dialog")
            .w(px(504.))
            .max_w_full()
            .rounded(tokens().layout.radius_md + space.xs)
            .overflow_hidden()
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .h(HEADER_HEIGHT)
                    .w_full()
                    .flex_shrink_0()
                    .justify_between()
                    .items_center()
                    .px(space.lg)
                    .border_b_1()
                    .border_color(p.hairline)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(t(Msg::SettingsTitle)),
                    )
                    .child(
                        Button::new("settings-close")
                            .ghost()
                            .with_size(px(28.))
                            .icon(Icon::new(Lucide::X).size(px(15.)))
                            .accessibility_label(t(Msg::Close))
                            .tooltip(t(Msg::Close))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    ),
            )
            .child(body)
            .into_any_element()
    }
}

fn section(title: Msg, p: Palette, content: impl FnOnce(Div) -> Div) -> Div {
    let tkn = tokens();
    v_flex()
        .w_full()
        .gap(tkn.space.sm)
        .child(
            div()
                .px(tkn.space.xxs)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_secondary)
                .child(t(title)),
        )
        .child(content(
            v_flex()
                .w_full()
                .px(tkn.space.md)
                .rounded(tkn.layout.radius_md)
                .bg(p.window_bg)
                .border_1()
                .border_color(p.hairline),
        ))
}

fn divider(p: Palette) -> Div {
    div().w_full().h(px(1.)).flex_shrink_0().bg(p.hairline)
}

fn preference_row(label: Msg, control: impl IntoElement, p: Palette) -> Div {
    h_flex()
        .w_full()
        .min_h(px(44.))
        .gap(tokens().space.md)
        .justify_between()
        .items_center()
        .child(div().text_sm().text_color(p.text).child(t(label)))
        .child(control)
}

fn choices(
    prefix: &'static str,
    options: &[(&'static str, &str, bool)],
    p: Palette,
    cx: &mut Context<AceApp>,
    on_pick: impl Fn(&mut AceApp, &'static str, &mut Window, &mut Context<AceApp>) + 'static + Copy,
) -> AnyElement {
    let tkn = tokens();
    let active = ButtonCustomVariant::new(cx)
        .color(p.selected_bg.into())
        .foreground(p.text.into())
        .hover(p.selected_bg.into())
        .active(p.selected_bg.into());
    let mut row = h_flex()
        .flex_shrink_0()
        .gap(tkn.space.xxs)
        .p(tkn.space.xxs)
        .rounded(tkn.layout.radius_md)
        .bg(p.surface_subtle);
    for (id, label, selected) in options.iter().copied() {
        let button_id = SharedString::from(format!("{prefix}-{id}"));
        row = row.child(
            Button::new(button_id)
                .ghost()
                .when(selected, |button| {
                    button.custom(active).font_weight(FontWeight::SEMIBOLD)
                })
                .selected(selected)
                .toggled(selected)
                .xsmall()
                .w(px(98.))
                .h(px(26.))
                .rounded(tkn.layout.radius_sm)
                .label(SharedString::from(label.to_owned()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    on_pick(this, id, window, cx);
                })),
        );
    }
    row.into_any_element()
}

fn about_section(p: Palette) -> Div {
    let tkn = tokens();
    section(Msg::AboutTitle, p, |card| {
        card.child(
            h_flex()
                .w_full()
                .py(tkn.space.md)
                .gap(tkn.space.md)
                .items_center()
                .child(
                    img("icons/ace-64.png")
                        .size(px(32.))
                        .rounded(tkn.layout.radius_md)
                        .flex_shrink_0(),
                )
                .child(
                    v_flex()
                        .gap(tkn.space.xxs)
                        .child(
                            h_flex()
                                .gap(tkn.space.sm)
                                .items_center()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child("Ace"))
                                .child(
                                    div()
                                        .px(tkn.space.xs)
                                        .rounded(tkn.layout.radius_sm)
                                        .bg(p.surface_subtle)
                                        .text_xs()
                                        .text_color(p.text_secondary)
                                        .child(env!("CARGO_PKG_VERSION")),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(t_str(Msg::AboutLicenseValue)),
                        ),
                ),
        )
        .child(divider(p))
        .child(
            h_flex()
                .py(tkn.space.xs)
                .gap(tkn.space.sm)
                .child(link_button(
                    "about-repo",
                    Msg::AboutRepository,
                    "https://github.com/imaben/Ace",
                ))
                .child(link_button(
                    "about-releases",
                    Msg::AboutReleases,
                    "https://github.com/imaben/Ace/releases",
                )),
        )
    })
}

fn format_checked_at(raw: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(raw) {
        Ok(dt) => dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        Err(_) => raw.to_string(),
    }
}

fn update_status_block(
    settings: &ace_core::AppSettings,
    status: Option<&UpdateStatus>,
    p: Palette,
    cx: &mut Context<AceApp>,
) -> Div {
    let space = tokens().space;
    let last_check = status
        .and_then(|s| s.checked_at.as_deref())
        .or(settings.general.last_check_at.as_deref())
        .map(format_checked_at)
        .unwrap_or_else(|| t_str(Msg::NeverChecked).to_owned());
    let phase = status.map_or(UpdatePhase::Disabled, |s| s.phase);
    let busy = matches!(
        phase,
        UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Installing
    );
    let indicator = match phase {
        UpdatePhase::UpToDate => p.success,
        UpdatePhase::Error => p.danger,
        UpdatePhase::Idle | UpdatePhase::Disabled => p.text_muted,
        _ => p.accent,
    };
    let message = match status {
        None => t_str(Msg::UpdateStatusDisabled).to_owned(),
        Some(status) => {
            let version = status
                .available_version
                .as_deref()
                .unwrap_or(env!("CARGO_PKG_VERSION"));
            let percent = match (status.received, status.total) {
                (received, Some(total)) if total > 0 => {
                    format!("{}%", (received.saturating_mul(100) / total).min(100))
                }
                (received, _) => format!("{received} B"),
            };
            match phase {
                UpdatePhase::Disabled => t_str(Msg::UpdateStatusDisabled).to_string(),
                UpdatePhase::Idle => t_str(Msg::UpdateStatusIdle).to_string(),
                UpdatePhase::Checking => t_str(Msg::UpdateStatusChecking).to_string(),
                UpdatePhase::UpToDate => t_str(Msg::UpdateStatusUpToDate).to_string(),
                UpdatePhase::Available => tf(Msg::UpdateStatusAvailable, &[("version", version)]),
                UpdatePhase::Downloading => tf(
                    Msg::UpdateStatusDownloading,
                    &[("version", version), ("percent", &percent)],
                ),
                UpdatePhase::Ready => tf(Msg::UpdateStatusReady, &[("version", version)]),
                UpdatePhase::Installing => t_str(Msg::UpdateStatusInstalling).to_string(),
                UpdatePhase::Error => tf(
                    Msg::UpdateStatusError,
                    &[("error", status.error.as_deref().unwrap_or("unknown"))],
                ),
            }
        }
    };

    let check = Button::new("settings-check-now")
        .small()
        .label(t(Msg::CheckNow))
        .when(!busy, |button| {
            button.icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
        })
        .loading(busy)
        .disabled(phase == UpdatePhase::Disabled)
        .on_click(|_, _, _| {
            if let Some(updater) = ace_update::Updater::global() {
                updater.request_check();
            }
        });

    v_flex()
        .w_full()
        .py(space.md)
        .gap(space.sm)
        .child(
            h_flex()
                .w_full()
                .gap(space.md)
                .items_center()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_start()
                        .gap(space.sm)
                        .child(
                            div()
                                .mt(px(5.))
                                .size(px(6.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(indicator),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(space.xxs)
                                .child(div().text_sm().text_color(p.text).child(message))
                                .child(
                                    h_flex()
                                        .gap(space.xs)
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(t(Msg::LastUpdateCheck))
                                        .child(last_check),
                                ),
                        ),
                )
                .child(check),
        )
        .when(
            phase == UpdatePhase::Ready || status.is_some_and(|s| s.notes_url.is_some()),
            |block| {
                block.child(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(space.sm)
                        .when_some(status.and_then(|s| s.notes_url.clone()), |row, url| {
                            row.child(link_button(
                                "settings-release-page",
                                Msg::OpenReleasePage,
                                url,
                            ))
                        })
                        .when(phase == UpdatePhase::Ready, |row| {
                            row.child(
                                Button::new("settings-install")
                                    .primary()
                                    .small()
                                    .label(t(Msg::RestartAndInstall))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.install_ready_update(cx);
                                    })),
                            )
                        }),
                )
            },
        )
}

fn link_button(id: &'static str, label: Msg, url: impl Into<SharedString>) -> Button {
    let url = url.into();
    Button::new(id)
        .ghost()
        .small()
        .label(t(label))
        .icon(Icon::new(Lucide::ArrowUpRight).size(px(12.)))
        .on_click(move |_, _, _| {
            let _ = crate::gui::open_url::open_in_browser(&url);
        })
}

#[cfg(test)]
mod tests {
    use super::format_checked_at;

    #[test]
    fn formats_rfc3339_last_check_without_nanos() {
        let formatted = format_checked_at("2026-12-04T02:58:21.889939900+00:00");
        assert!(!formatted.contains('T'), "{formatted}");
        assert!(!formatted.contains("889"), "{formatted}");
        assert!(formatted.starts_with("2026-12-0"), "{formatted}");
        assert_eq!(formatted.len(), "2026-12-04 10:58".len(), "{formatted}");
    }
}
