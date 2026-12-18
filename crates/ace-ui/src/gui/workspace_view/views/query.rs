//! Query view and result pane.

use crate::gui::loading::{
    loading_inline_with_action, loading_pane,
};
use crate::gui::root::AceApp;
use crate::gui::shortcuts::mod_shortcut;
use crate::gui::state::{QueryDrawerTab, WorkspaceSession};
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable, ResizableState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

use super::super::widgets::one_line_trim;

/// Windows mouse wheels often request many lines per notch (commonly 10). The
/// query editor pane is only ~10 rows tall, so an uncapped notch skips almost a
/// full page. Cap ordinary line deltas; leave pixel/trackpad scrolling alone.
const QUERY_EDITOR_WHEEL_LINE_CAP: f32 = 3.0;

/// Capture-phase overlay that dampens mouse-wheel line scrolling over the SQL
/// editor without blocking clicks or typing.
fn query_editor_wheel_dampen(editor: Entity<EditorState>) -> impl IntoElement {
    canvas(
        |_bounds, _, _| {},
        move |bounds, _, window, _| {
            let pending = Rc::new(Cell::new(None::<Point<Pixels>>));
            window.on_mouse_event({
                let editor = editor.clone();
                move |event: &ScrollEvent, phase, window, cx| {
                    if !phase.capture() || !bounds.contains(&event.position) {
                        return;
                    }
                    let ScrollDelta::Lines(lines) = event.delta else {
                        return;
                    };
                    if !lines.x.is_finite() || !lines.y.is_finite() {
                        return;
                    }
                    if lines.x == 0. && lines.y == 0. {
                        return;
                    }

                    let capped = point(
                        lines.x.clamp(-QUERY_EDITOR_WHEEL_LINE_CAP, QUERY_EDITOR_WHEEL_LINE_CAP),
                        lines.y.clamp(-QUERY_EDITOR_WHEEL_LINE_CAP, QUERY_EDITOR_WHEEL_LINE_CAP),
                    );
                    // Already within the cap — let the editor handle it normally.
                    if capped == lines {
                        return;
                    }

                    editor.update(cx, |ed, cx| {
                        let line_height = ed.line_height().unwrap_or_else(|| window.line_height());
                        let delta = point(line_height * capped.x, line_height * capped.y);
                        let base = pending.get().unwrap_or_else(|| ed.scroll_offset());
                        let next = base + delta;
                        pending.set(Some(next));
                        ed.set_scroll_offset(next, cx);
                    });
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl AceApp {
    pub(crate) fn render_query_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawer_open = session.query_drawer_open;
        let drawer_tab = session.query_drawer;
        let result_count = session.query_results.len();
        let active_res = session.active_result_idx;
        let query_error = session.query_error.clone();
        let query_msg = session.query_message.clone();
        let query_loading = session.loading.query();
        let selected_rows = session
            .query_result_table
            .read(cx)
            .delegate()
            .selected_row_count();
        let has_result_rows = session
            .query_results
            .get(session.active_result_idx)
            .is_some_and(|r| !r.rows.is_empty());

        let editor_pane = v_flex()
            .size_full()
            .bg(p.window_bg)
            // Query Toolbar
            .child(
                h_flex()
                    .h(px(34.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .bg(p.toolbar_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Button::new("qry-run-sel")
                            .primary()
                            .xsmall()
                            .loading(query_loading)
                            .icon(Icon::new(Lucide::Play).size(px(11.)))
                            .label(t(Msg::RunCurrent))
                            .tooltip(if cfg!(target_os = "macos") {
                                tf(
                                    Msg::RunSelectedSqlAtCursor,
                                    &[
                                        ("primary", &mod_shortcut("Enter")),
                                        ("secondary", &mod_shortcut("R")),
                                    ],
                                )
                            } else {
                                tf(
                                    Msg::RunSelectedSqlAtCursorF5,
                                    &[
                                        ("primary", &mod_shortcut("Enter")),
                                        ("secondary", &mod_shortcut("R")),
                                    ],
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_custom_query(true, window, cx);
                            })),
                    )
                    .child(
                        Button::new("qry-run-all")
                            .outline()
                            .xsmall()
                            .disabled(query_loading)
                            .icon(Icon::new(Lucide::CirclePlay).size(px(12.)))
                            .label(t(Msg::RunAll))
                            .tooltip(tf(
                                Msg::RunAllQueriesInEditor,
                                &[
                                    ("primary", &mod_shortcut("Shift+R")),
                                    ("secondary", &mod_shortcut("Shift+Enter")),
                                ],
                            ))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_custom_query(false, window, cx);
                            })),
                    )
                    .when_some(session.query_cancel.as_ref(), |toolbar, cancel| {
                        toolbar.child(
                            Button::new("qry-stop")
                                .outline()
                                .xsmall()
                                .label(t(Msg::StopQuery))
                                .disabled(cancel.is_cancelled())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_editor_query(cx);
                                })),
                        )
                    })
                    .child(div().w(px(1.)).h(px(16.)).bg(p.hairline))
                    .child(
                        Button::new("qry-format")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Sparkles).size(px(12.)))
                            .label(t(Msg::Format))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.format_query_editor(window, cx);
                            })),
                    )
                    .child(
                        Button::new("qry-explain")
                            .disabled(query_loading || !session.conn.capabilities().explain)
                            .ghost()
                            .xsmall()
                            .label("EXPLAIN")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.explain_query(window, cx);
                            })),
                    )
                    .child(
                        Button::new("qry-save-fav")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Bookmark).size(px(12.)))
                            .label(t(Msg::Save))
                            .tooltip(t(Msg::SaveQueryToFavorites))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_save_query_favorite_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("qry-clear")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Trash).size(px(12.)))
                            .tooltip(t(Msg::ClearEditor))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_query_editor(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(if query_loading {
                        let can_stop = session.active_cancel.is_some();
                        loading_inline_with_action(
                            t(Msg::RunningQuery),
                            p,
                            can_stop.then(|| {
                                Button::new("qry-stop")
                                    .ghost()
                                    .xsmall()
                                    .icon(
                                        Icon::new(Lucide::CircleStop)
                                            .size(px(12.))
                                            .text_color(p.danger),
                                    )
                                    .label(t(Msg::StopQuery))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel_active_work(window, cx);
                                    }))
                                    .into_any_element()
                            }),
                        )
                    } else {
                        div()
                            .text_size(px(11.))
                            .text_color(if query_error.is_some() {
                                p.danger
                            } else {
                                p.text_muted
                            })
                            .child(query_msg)
                            .into_any_element()
                    })
                    .child(
                        Button::new("qry-drawer-toggle")
                            .ghost()
                            .xsmall()
                            .toggled(drawer_open)
                            .icon(Icon::new(Lucide::Clock).size(px(12.)))
                            .label(t(Msg::History))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.active_tab_mut().session.as_mut() {
                                    s.query_drawer_open = !s.query_drawer_open;
                                }
                                cx.notify();
                            })),
                    ),
            )
            // Multi-line SQL Code Editor with syntax highlighting & line numbers
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        Editor::new(&session.query_editor)
                            .h_full()
                            .bordered(false)
                            .small(),
                    )
                    .child(query_editor_wheel_dampen(session.query_editor.clone())),
            );

        let result_pane = v_flex()
            .size_full()
            .bg(p.window_bg)
            // Multiple result set switcher if >1 result set
            .when(result_count > 1, |el| {
                el.child(
                    h_flex()
                        .h(px(26.))
                        .w_full()
                        .px(px(8.))
                        .gap(px(4.))
                        .items_center()
                        .bg(p.toolbar_bg)
                        .border_b_1()
                        .border_color(p.border)
                        .children((0..result_count).map(|i| {
                            let is_act = i == active_res;
                            let rows_n = session.query_results[i].rows.len();
                            div()
                                .id(SharedString::from(format!("qres-tab-{i}")))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.))
                                .when(is_act, |b| {
                                    b.bg(p.accent_subtle)
                                        .text_color(p.accent)
                                        .font_weight(FontWeight::MEDIUM)
                                })
                                .when(!is_act, |b| {
                                    b.text_color(p.text_muted).hover(|h| h.bg(p.hover_bg))
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_query_result_set(i, window, cx);
                                }))
                                .child(tf(
                                    Msg::ResultN,
                                    &[("n", &(i + 1).to_string()), ("rows", &rows_n.to_string())],
                                ))
                        })),
                )
            })
            .child(if let Some(err) = query_error {
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        div().w_full().p(px(16.)).child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .p(px(12.))
                                .gap(px(8.))
                                .items_start()
                                .rounded(px(8.))
                                .bg(p.danger_subtle)
                                .border_1()
                                .border_color(p.danger)
                                .child(
                                    div().flex_shrink_0().child(
                                        Icon::new(Lucide::CircleAlert)
                                            .size(px(15.))
                                            .text_color(p.danger),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .whitespace_normal()
                                        .text_xs()
                                        .font_family("Menlo")
                                        .text_color(p.danger)
                                        .child(err),
                                ),
                        ),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(has_result_rows, |el| {
                        el.child(
                            h_flex()
                                .h(px(28.))
                                .w_full()
                                .px(px(8.))
                                .gap(px(6.))
                                .items_center()
                                .bg(p.toolbar_bg)
                                .border_b_1()
                                .border_color(p.border)
                                .child(
                                    Button::new("qres-select-all")
                                        .ghost()
                                        .xsmall()
                                        .label(t(Msg::SelectAll))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.select_all_query_result_rows(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("qres-delete")
                                        .ghost()
                                        .xsmall()
                                        .disabled(
                                            selected_rows == 0 || !session.supports_gui_mutations(),
                                        )
                                        .icon(Icon::new(Lucide::Trash).size(px(11.)))
                                        .label(t(Msg::Delete))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.request_delete_query_result_rows(window, cx);
                                        })),
                                )
                                .child(div().flex_1())
                                .when(selected_rows > 0, |el| {
                                    el.child(
                                        div().text_size(px(11.)).text_color(p.text_muted).child(
                                            tf(
                                                Msg::QueryRowsSelected,
                                                &[("count", &selected_rows.to_string())],
                                            ),
                                        ),
                                    )
                                }),
                        )
                    })
                    .child(loading_pane(
                        "query-result-loading",
                        query_loading,
                        result_count == 0,
                        "Running query…",
                        p,
                        DataTable::new(&session.query_result_table)
                            .stripe(true)
                            .bordered(false)
                            .small(),
                    ))
                    .into_any_element()
            });

        let main_query_split = v_resizable("query-editor-split")
            .on_resize(cx.listener(|this, state: &Entity<ResizableState>, _window, cx| {
                if let Some(height) = state.read(cx).sizes().first().copied() {
                    this.save_query_editor_height(f32::from(height));
                }
            }))
            .child(
                resizable_panel()
                    .size(px(self.query_editor_height))
                    .size_range(
                        px(ace_core::QUERY_EDITOR_HEIGHT_MIN_PX)
                            ..px(ace_core::QUERY_EDITOR_HEIGHT_MAX_PX),
                    )
                    .child(editor_pane),
            )
            .child(resizable_panel().child(result_pane));

        if !drawer_open {
            return div().size_full().child(main_query_split).into_any_element();
        }

        let drawer = v_flex()
            .size_full()
            .bg(p.sidebar_bg)
            // Drawer tabs: History | Favorites
            .child(
                h_flex()
                    .h(px(34.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .bg(p.toolbar_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Button::new("qdr-hist")
                            .ghost()
                            .xsmall()
                            .toggled(drawer_tab == QueryDrawerTab::History)
                            .label(t(Msg::History))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.active_tab_mut().session.as_mut() {
                                    s.query_drawer = QueryDrawerTab::History;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("qdr-favs")
                            .ghost()
                            .xsmall()
                            .toggled(drawer_tab == QueryDrawerTab::Favorites)
                            .label(t(Msg::Favorites))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.active_tab_mut().session.as_mut() {
                                    s.query_drawer = QueryDrawerTab::Favorites;
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .when(
                        drawer_tab == QueryDrawerTab::History && !self.query_history.is_empty(),
                        |el| {
                            el.child(
                                Button::new("qdr-clear-hist")
                                    .ghost()
                                    .xsmall()
                                    .icon(Icon::new(Lucide::Trash).size(px(11.)))
                                    .tooltip(t(Msg::ClearQueryHistory))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_query_history(cx);
                                    })),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .p(px(6.))
                            .gap(px(4.))
                            .children(match drawer_tab {
                                QueryDrawerTab::History => self
                                    .query_history
                                    .iter()
                                    .take(50)
                                    .map(|entry| {
                                        let sql = entry.sql.clone();
                                        let preview = one_line_trim(&sql, 80);
                                        let ok = entry.success;
                                        let ms = entry.duration_ms;
                                        let entry_id = entry.id;
                                        v_flex()
                                            .id(SharedString::from(format!("qhist-{}", entry.id)))
                                            .w_full()
                                            .p(px(7.))
                                            .gap(px(2.))
                                            .rounded(px(5.))
                                            .bg(p.card_bg)
                                            .border_1()
                                            .border_color(p.hairline)
                                            .cursor_pointer()
                                            .hover(|h| h.border_color(p.accent))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.load_sql_into_editor(sql.clone(), window, cx);
                                            }))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .gap(px(5.))
                                                    .items_center()
                                                    .child(
                                                        Icon::new(if ok {
                                                            Lucide::CircleCheck
                                                        } else {
                                                            Lucide::CircleX
                                                        })
                                                        .size(px(11.))
                                                        .text_color(if ok {
                                                            p.success
                                                        } else {
                                                            p.danger
                                                        }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .text_size(px(10.))
                                                            .text_color(p.text_muted)
                                                            .child(format!("{ms} ms")),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "qhist-del-{entry_id}"
                                                            )))
                                                            .p(px(2.))
                                                            .rounded(px(3.))
                                                            .hover(|h| h.bg(p.hover_bg))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.delete_query_history_entry(
                                                                    entry_id, cx,
                                                                );
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(Lucide::Trash)
                                                                    .size(px(10.))
                                                                    .text_color(p.text_muted),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_family("Menlo")
                                                    .text_color(p.text)
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .whitespace_nowrap()
                                                    .child(preview),
                                            )
                                            .into_any_element()
                                    })
                                    .collect::<Vec<_>>(),
                                QueryDrawerTab::Favorites => self
                                    .query_favorites
                                    .iter()
                                    .map(|fav| {
                                        let sql = fav.sql.clone();
                                        let fav_id = fav.id;
                                        let preview = one_line_trim(&sql, 70);
                                        v_flex()
                                            .id(SharedString::from(format!("qfav-{}", fav.id)))
                                            .w_full()
                                            .p(px(7.))
                                            .gap(px(2.))
                                            .rounded(px(5.))
                                            .bg(p.card_bg)
                                            .border_1()
                                            .border_color(p.hairline)
                                            .cursor_pointer()
                                            .hover(|h| h.border_color(p.accent))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.load_sql_into_editor(sql.clone(), window, cx);
                                            }))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(p.text)
                                                            .child(fav.name.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "qfav-del-{fav_id}"
                                                            )))
                                                            .p(px(2.))
                                                            .rounded(px(3.))
                                                            .hover(|h| h.bg(p.hover_bg))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.delete_query_favorite(
                                                                        fav_id, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(Lucide::Trash)
                                                                    .size(px(11.))
                                                                    .text_color(p.text_muted),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_family("Menlo")
                                                    .text_color(p.text_muted)
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .whitespace_nowrap()
                                                    .child(preview),
                                            )
                                            .into_any_element()
                                    })
                                    .collect::<Vec<_>>(),
                            }),
                    ),
            );

        div()
            .size_full()
            .child(
                h_resizable("query-drawer-split")
                    .child(resizable_panel().child(main_query_split))
                    .child(
                        resizable_panel()
                            .size(px(250.))
                            .size_range(px(180.)..px(420.))
                            .child(drawer),
                    ),
            )
            .into_any_element()
    }

    // ─── Bottom Collapsible SQL Console (Sequel Ace Signature Feature) ──────


}
