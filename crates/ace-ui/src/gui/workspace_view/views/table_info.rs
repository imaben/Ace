//! Table info view.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::loading::{
    loading_pane, loading_pane_empty,
};
use crate::gui::root::AceApp;
use crate::gui::state::{ObjectAction, WorkspaceSession};
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, t_str, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::super::widgets::{empty_view, info_kv};

impl AceApp {
    pub(crate) fn render_table_info_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let struct_loading = session.loading.structure();
        let Some(meta) = &session.table_meta else {
            if session.selected_table.is_some() && struct_loading {
                return loading_pane_empty("table-info-loading", t(Msg::LoadingTableInfo), p);
            }
            return empty_view(t(Msg::SelectTableForTableInfo), p);
        };
        let is_sqlite = session.info.engine == ace_core::EngineKind::Sqlite;
        let create_sql = meta.create_sql.clone().unwrap_or_else(|| "—".into());
        let create_sql_copy = create_sql.clone();
        let row_count_text = session.row_count_label();

        let content = div()
            .size_full()
            .bg(p.window_bg)
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(860.))
                    .p(px(20.))
                    .gap(px(16.))
                    // Header + quick maintenance actions
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .pb(px(10.))
                            .border_b_1()
                            .border_color(p.hairline)
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child(meta.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child(format!("{}.{}", meta.database, meta.name)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap(px(6.))
                                    .child(
                                        Button::new("info-rename")
                                            .outline()
                                            .xsmall()
                                            .disabled(
                                                !session.supports_gui_mutations()
                                                    || !session.can_perform_on_selected(
                                                        ObjectAction::Rename,
                                                    ),
                                            )
                                            .label(t(Msg::RenameEllipsis))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_rename_table_modal(window, cx);
                                            })),
                                    )
                                    .when(!is_sqlite && session.supports_gui_mutations(), |el| {
                                        let can_maint = session
                                            .can_perform_on_selected(ObjectAction::EditStructure);
                                        el.child(
                                            Button::new("info-optimize")
                                                .outline()
                                                .xsmall()
                                                .disabled(!can_maint)
                                                .label(t(Msg::Optimize))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.run_table_maintenance(
                                                        "OPTIMIZE TABLE",
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("info-analyze")
                                                .outline()
                                                .xsmall()
                                                .disabled(!can_maint)
                                                .label(t(Msg::Analyze))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.run_table_maintenance(
                                                        "ANALYZE TABLE",
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("info-check")
                                                .outline()
                                                .xsmall()
                                                .disabled(!can_maint)
                                                .label(t(Msg::Check))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.run_table_maintenance(
                                                        "CHECK TABLE",
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("info-truncate")
                                            .danger()
                                            .xsmall()
                                            .disabled(
                                                !session.supports_gui_mutations()
                                                    || !session.can_perform_on_selected(
                                                        ObjectAction::Truncate,
                                                    ),
                                            )
                                            .label(t(Msg::TruncateEllipsis))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.request_truncate_selected_table(cx);
                                            })),
                                    ),
                            ),
                    )
                    // Metadata card
                    .child(
                        v_flex()
                            .w_full()
                            .rounded(px(8.))
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.border)
                            .p(px(14.))
                            .gap(px(8.))
                            .child(info_kv(
                                t(Msg::Engine),
                                meta.engine.as_deref().unwrap_or("—"),
                                p,
                            ))
                            .child(info_kv(
                                t(Msg::Encoding),
                                meta.charset.as_deref().unwrap_or("—"),
                                p,
                            ))
                            .child(info_kv(
                                t(Msg::Collation),
                                meta.collation.as_deref().unwrap_or("—"),
                                p,
                            ))
                            .child(info_kv(t(Msg::RowCount), &row_count_text, p))
                            .child(info_kv(t(Msg::Columns), &meta.columns.len().to_string(), p))
                            .child(info_kv(t(Msg::Indexes), &meta.indexes.len().to_string(), p))
                            .child(info_kv(
                                t(Msg::AutoIncrement),
                                &meta
                                    .auto_increment
                                    .map(|n| n.to_string())
                                    .unwrap_or_else(|| "—".into()),
                                p,
                            ))
                            .when(!is_sqlite && session.supports_gui_mutations(), |el| {
                                el.child(
                                    h_flex()
                                        .w_full()
                                        .pt(px(4.))
                                        .gap(px(8.))
                                        .items_center()
                                        .child(
                                            div()
                                                .w(px(120.))
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(t(Msg::Comment)),
                                        )
                                        .child(
                                            div().flex_1().child(
                                                Input::new(&session.table_comment_input)
                                                    .with_size(CONTROL_SIZE),
                                            ),
                                        )
                                        .child(
                                            Button::new("info-save-comment")
                                                .outline()
                                                .xsmall()
                                                .label(t(Msg::Save))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_table_comment(window, cx);
                                                })),
                                        ),
                                )
                            }),
                    )
                    // CREATE TABLE syntax box
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(6.))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.text_secondary)
                                            .child(t(Msg::TableCreateSyntax)),
                                    )
                                    .child(
                                        Button::new("info-copy-ddl")
                                            .ghost()
                                            .xsmall()
                                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                                            .label(t(Msg::CopySyntax))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    create_sql_copy.clone(),
                                                ));
                                                this.set_session_status(
                                                    t_str(Msg::CopiedCreateSyntax),
                                                    cx,
                                                );
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .p(px(14.))
                                    .rounded(px(8.))
                                    .bg(p.code_bg)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family("Menlo")
                                            .text_color(p.text)
                                            .child(create_sql),
                                    ),
                            ),
                    ),
            );

        loading_pane(
            "table-info-refresh",
            struct_loading,
            false,
            t(Msg::RefreshingTableInfo),
            p,
            content,
        )
    }

    // ─── View 6: Custom Query ───────────────────────────────────────────────


}
