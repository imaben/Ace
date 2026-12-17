//! Tab bar and toolbars.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::apply_locale;
use crate::gui::root::AceApp;
use crate::gui::shortcuts::mod_shortcut;
use crate::gui::state::WorkspaceSession;
use crate::gui::theme::{favorite_tint, Palette};
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::gui::window_tabs::can_close_tab;
use crate::i18n::{current_locale, t, t_str, tf, Locale, Msg};
use crate::views::MainViewTab;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::select::Select;
use gpui_kit::component::{
    h_flex, Icon, Sizable as _, TitleBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::widgets::{tab_icon, toolbar_menu_item};

#[cfg(windows)]
fn tab_insert_marker(accent: Rgba) -> impl IntoElement {
    div()
        .absolute()
        .left(px(-3.))
        .top(px(3.))
        .bottom(px(3.))
        .w(px(2.))
        .rounded(px(1.))
        .bg(accent)
}


impl AceApp {
    pub(crate) fn render_tab_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::for_app(cx);
        let active_idx = self.active_tab;
        let can_close = can_close_tab(self.tabs.len());
        #[cfg(windows)]
        let placement = hovered_placement(&cx.entity(), cx);

        let tab_strip = h_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(4.))
            .items_center();
        #[cfg(windows)]
        let tab_strip = tab_strip
            .when(placement == Some(TabPlacement::Merge), |el| {
                el.border_b_2().border_color(p.accent)
            })
            .child(self.tab_drop_target.hit_area());
        let new_tab_area = div()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            });
        #[cfg(windows)]
        let new_tab_area = new_tab_area
            .relative()
            .when(placement == Some(TabPlacement::End), |el| {
                el.child(tab_insert_marker(p.accent))
            });

        TitleBar::new()
            .bg(p.tabbar_bg)
            .border_color(p.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(4.))
                    .items_center()
                    .child(
                        tab_strip
                            .when(!cfg!(target_os = "macos"), |el| {
                                el.child(
                                    div().flex().items_center().mr(px(4.)).child(
                                        img("icons/ace-64.png")
                                            .size(px(18.))
                                            .rounded(px(4.))
                                            .flex_shrink_0(),
                                    ),
                                )
                            })
                            .children(self.tabs.iter().enumerate().map(|(idx, tab)| {
                                let is_active = idx == active_idx;
                                let title = tab.title(cx);
                                let tint = favorite_tint(tab.color_index());
                                let connected = tab.session.is_some();

                                let is_sync = tab.sync.is_some();
                                let item = h_flex()
                                    .id(SharedString::from(format!("win-tab-{}", tab.id)))
                                    .occlude()
                                    .h(px(24.))
                                    .max_w(px(220.))
                                    .min_w(px(110.))
                                    .px(px(9.))
                                    .gap(px(6.))
                                    .items_center()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .when(is_active, |el| {
                                        el.bg(p.toolbar_bg).border_1().border_color(p.border)
                                    })
                                    .when(!is_active, |el| el.hover(|h| h.bg(p.hover_bg)))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.switch_tab(idx, cx);
                                    }));
                                #[cfg(windows)]
                                let item = item
                                    .relative()
                                    .child(self.tab_drop_target.tab_hit_area(tab.id))
                                    .when(placement == Some(TabPlacement::Before(tab.id)), |el| {
                                        el.child(tab_insert_marker(p.accent))
                                    })
                                    .when(
                                        self.modal.is_none() && tab.can_move_between_windows(),
                                        |el| {
                                            let source = cx.entity().downgrade();
                                            let drag_title = SharedString::from(title.clone());
                                            el.on_drag(tab.id, move |id, _, window, cx| {
                                                crate::gui::window_tab_drag::start_drag(
                                                    *id,
                                                    drag_title.clone(),
                                                    source.clone(),
                                                    window,
                                                    cx,
                                                )
                                            })
                                        },
                                    );

                                item.child(if is_sync {
                                    Icon::new(Lucide::ArrowLeftRight)
                                        .size(px(11.))
                                        .text_color(if is_active { p.accent } else { p.text_muted })
                                        .into_any_element()
                                } else {
                                    match tint {
                                        Some(c) => div()
                                            .size(px(7.))
                                            .rounded(px(4.))
                                            .bg(c)
                                            .flex_shrink_0()
                                            .into_any_element(),
                                        None => div()
                                            .size(px(7.))
                                            .rounded(px(4.))
                                            .bg(if connected {
                                                p.success
                                            } else {
                                                p.text_disabled
                                            })
                                            .flex_shrink_0()
                                            .into_any_element(),
                                    }
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(11.))
                                        .when(is_active, |el| {
                                            el.font_weight(FontWeight::MEDIUM).text_color(p.text)
                                        })
                                        .when(!is_active, |el| el.text_color(p.text_muted))
                                        .when_some(tint, |el, color| el.text_color(color))
                                        .child(title),
                                )
                                .when(can_close, |el| {
                                    el.child(
                                        div()
                                            .id(SharedString::from(format!("close-tab-{}", tab.id)))
                                            .size(px(15.))
                                            .rounded(px(3.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .hover(|h| h.bg(p.hover_bg))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.close_tab(idx, window, cx);
                                            }))
                                            .child(
                                                Icon::new(Lucide::X)
                                                    .size(px(10.))
                                                    .text_color(p.text_muted),
                                            ),
                                    )
                                })
                            }))
                            .child(
                                new_tab_area.child(
                                    Button::new("new-win-tab")
                                        .ghost()
                                        .xsmall()
                                        .icon(Icon::new(Lucide::Plus).size(px(12.)))
                                        .tooltip(tf(
                                            Msg::NewConnectionTabShortcut,
                                            &[("shortcut", &mod_shortcut("T"))],
                                        ))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.new_tab(window, cx);
                                        })),
                                ),
                            )
                            .child(div().flex_1()),
                    )
                    .child(
                        div()
                            .occlude()
                            .mr(px(4.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new("global-theme-toggle")
                                    .ghost()
                                    .xsmall()
                                    .icon(
                                        Icon::new(if p.is_dark {
                                            Lucide::Sun
                                        } else {
                                            Lucide::Moon
                                        })
                                        .size(px(13.)),
                                    )
                                    .tooltip(if p.is_dark {
                                        t_str(Msg::SwitchToLightTheme)
                                    } else {
                                        t_str(Msg::SwitchToDarkTheme)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .occlude()
                            .mr(px(4.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new("global-language-toggle")
                                    .ghost()
                                    .xsmall()
                                    .label(current_locale().badge())
                                    .tooltip(t(Msg::SwitchLanguage))
                                    .on_click(cx.listener(|_this, _, _window, cx| {
                                        let next = match current_locale() {
                                            Locale::English => Locale::ChineseSimplified,
                                            Locale::ChineseSimplified => Locale::English,
                                        };
                                        apply_locale(next, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .occlude()
                            .mr(px(8.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new("global-open-settings")
                                    .ghost()
                                    .xsmall()
                                    .icon(Icon::new(Lucide::Settings).size(px(13.)))
                                    .tooltip(t(Msg::SettingsTitle))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_settings(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Inactive minimalist toolbar shown on the Connection screen (matches Sequel Ace chrome).
    pub(crate) fn render_connection_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::for_app(cx);
        h_flex()
            .h(px(40.))
            .w_full()
            .px(px(12.))
            .gap(px(14.))
            .items_center()
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .w(px(210.))
                    .gap(px(6.))
                    .items_center()
                    .child(
                        Icon::new(Lucide::Database)
                            .size(px(13.))
                            .text_color(p.text_disabled),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_disabled)
                            .child(t(Msg::ChooseDatabase)),
                    ),
            )
            .child(div().w(px(1.)).h(px(18.)).bg(p.hairline))
            .children(MainViewTab::all().iter().map(|tab| {
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .child(
                        Icon::new(tab_icon(*tab))
                            .size(px(13.))
                            .text_color(p.text_disabled),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_disabled)
                            .child(tab.localized_label()),
                    )
            }))
            .child(div().flex_1())
            .child(div().text_xs().text_color(p.text_disabled).child("Ace"))
            .into_any_element()
    }

    pub(super) fn render_workspace_toolbar(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_tab = session.main_tab;
        let console_count = session.console.len();
        let is_sqlite = session.info.engine == ace_core::EngineKind::Sqlite;
        let is_oracle = session.info.engine == ace_core::EngineKind::Oracle;
        let capabilities = session.conn.capabilities();
        let server_tools =
            capabilities.process_list || capabilities.server_variables || capabilities.users;

        h_flex()
            .h(px(42.))
            .w_full()
            .px(px(10.))
            .gap(px(8.))
            .items_center()
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            // Left: Choose Database dropdown + Add/Refresh DB
            .child(
                h_flex()
                    .w(px(218.))
                    .flex_shrink_0()
                    .gap(px(4.))
                    .items_center()
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&session.db_select)
                                .with_size(CONTROL_SIZE)
                                .disabled(is_oracle && session.loading.objects())
                                .placeholder(t(if is_oracle {
                                    Msg::ChooseSchema
                                } else {
                                    Msg::ChooseDatabase
                                }))
                                .menu_width(px(220.)),
                        ),
                    )
                    .when(!is_sqlite && !is_oracle, |el| {
                        el.child(
                            Button::new("tb-add-db")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::Plus).size(px(12.)))
                                .tooltip(t(Msg::AddDatabase))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_add_database_modal(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-drop-db")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::Minus).size(px(12.)))
                                .tooltip(t(Msg::DropCurrentDatabase))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_drop_current_database(cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("tb-refresh-dbs")
                            .ghost()
                            .xsmall()
                            .loading(session.loading.objects())
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .tooltip(t(if is_oracle {
                                Msg::RefreshTables
                            } else {
                                Msg::RefreshDatabasesTables
                            }))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh_databases_and_tables(window, cx);
                            })),
                    ),
            )
            .child(div().w(px(1.)).h(px(20.)).bg(p.hairline))
            // Center: 6 Sequel Ace view buttons
            .child(h_flex().gap(px(2.)).items_center().children(
                MainViewTab::all().iter().enumerate().map(|(i, tab)| {
                    let mode = *tab;
                    let selected = active_tab == mode;
                    h_flex()
                        .id(SharedString::from(format!("view-tab-{}", mode.stable_id())))
                        .h(px(28.))
                        .px(px(9.))
                        .gap(px(5.))
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(selected, |el| {
                            el.bg(p.accent_subtle)
                                .text_color(p.accent)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!selected, |el| {
                            el.text_color(p.text_secondary)
                                .hover(|h| h.bg(p.hover_bg).text_color(p.text))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_main_tab(mode, cx);
                        }))
                        .child(
                            Icon::new(tab_icon(mode))
                                .size(px(13.))
                                .text_color(if selected { p.accent } else { p.text_muted }),
                        )
                        .child(div().text_xs().child(mode.localized_label()))
                        .when(false, |el| el.child(format!("{}", i + 1)))
                }),
            ))
            .child(div().flex_1())
            .when_some(favorite_tint(session.info.color_index), |el, tint| {
                let name = if session.info.name.is_empty() {
                    session.info.display_host().to_string()
                } else {
                    session.info.name.clone()
                };
                el.child(
                    div()
                        .max_w(px(155.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_xs()
                        .text_color(tint)
                        .child(name),
                )
            })
            // Status summary — content/query loading feedback lives in the pane badge,
            // so the toolbar stays a plain status line and avoids duplicate spinners.
            .child(
                div()
                    .max_w(px(240.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(11.))
                    .text_color(p.text_muted)
                    .child(session.status.clone()),
            )
            .child(div().w(px(1.)).h(px(20.)).bg(p.hairline))
            // Collapse Console / Export / Import / Sync / Server Tools / Disconnect
            // into one kebab menu so the toolbar stays quiet.
            .child({
                let app = cx.entity();
                let console_label: SharedString = if console_count > 0 {
                    tf(
                        Msg::SqlConsoleCount,
                        &[("count", &console_count.to_string())],
                    )
                    .into()
                } else {
                    t(Msg::ToggleSqlConsole)
                };
                Button::new("tb-more")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::EllipsisVertical).size(px(14.)))
                    .tooltip(t(Msg::WorkspaceMoreActions))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        menu.item(toolbar_menu_item(
                            console_label.clone(),
                            Lucide::SquareTerminal,
                            app.clone(),
                            |this, _, cx| this.toggle_console(cx),
                        ))
                        .item(toolbar_menu_item(
                            t(Msg::Export),
                            Lucide::Upload,
                            app.clone(),
                            |this, window, cx| this.open_export_modal(window, cx),
                        ))
                        .item(toolbar_menu_item(
                            t(Msg::Import),
                            Lucide::Download,
                            app.clone(),
                            |this, window, cx| this.open_import_modal(window, cx),
                        ))
                        .item(toolbar_menu_item(
                            t(Msg::DatabaseSync),
                            Lucide::ArrowLeftRight,
                            app.clone(),
                            |this, window, cx| {
                                this.open_sync(
                                    None,
                                    crate::gui::sync::SyncScope::Structure,
                                    crate::gui::sync::DataPolicy::InsertOnly,
                                    window,
                                    cx,
                                );
                            },
                        ))
                        .when(server_tools, |menu| {
                            menu.item(toolbar_menu_item(
                                t(Msg::ServerTools),
                                Lucide::Activity,
                                app.clone(),
                                |this, window, cx| this.open_server_tools_modal(window, cx),
                            ))
                        })
                        .separator()
                        .item(toolbar_menu_item(
                            t(Msg::Disconnect),
                            Lucide::LogOut,
                            app.clone(),
                            |this, _, cx| this.disconnect_active_tab(cx),
                        ))
                    })
            })
            .into_any_element()
    }


}
