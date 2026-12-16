//! Content view.

use crate::gui::content_edit::{content_row_range, has_next_content_page};
use crate::gui::design::CONTROL_SIZE;
use crate::gui::loading::loading_pane_with_action;
use crate::gui::root::AceApp;
use crate::gui::state::{ObjectAction, WorkspaceSession};
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, tf, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::Select;
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::super::widgets::empty_view;

impl AceApp {
    pub(crate) fn render_content_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if session.selected_table.is_none() {
            return empty_view(t(Msg::SelectTableToBrowseRows), p);
        }

        let offset = session.page_offset;
        let page = session.page_size;
        let loaded = session.content_table.read(cx).delegate().row_count();
        let has_prev = page > 0 && offset > 0;
        let has_next = has_next_content_page(
            offset,
            loaded,
            page,
            session.row_count.filter(|_| !session.row_count_is_estimate),
        );
        let has_filter = session.where_clause.is_some();
        let content_loading = session.loading.content();
        let selected_rows = session
            .content_table
            .read(cx)
            .delegate()
            .selected_row_count();

        let selected_cell_info = session.selected_cell.and_then(|(r, c)| {
            let col_name = session.content_columns.get(c)?;
            let val = Self::raw_cell_value(session, r, c, cx);
            let col_ty = Self::column_type_for(session, c);
            let mode = crate::gui::field_editors::detect_field_editor_mode(&val, col_ty.as_deref());
            Some((
                tf(
                    Msg::RowColumn,
                    &[("row", &(offset + r + 1).to_string()), ("column", col_name)],
                ),
                mode,
            ))
        });
        let can_edit_data = session.can_perform_on_selected(ObjectAction::EditData);
        let can_edit_rows = can_edit_data && (selected_rows > 0 || session.selected_cell.is_some());

        v_flex()
            .size_full()
            .bg(p.window_bg)
            // Sequel Ace Filter Bar: [Column] [Operator] [Value] [Filter] [Reset]
            .child(
                h_flex()
                    .h(px(36.))
                    .w_full()
                    .px(px(10.))
                    .gap(px(6.))
                    .items_center()
                    .bg(p.toolbar_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Icon::new(Lucide::Funnel)
                            .size(px(12.))
                            .text_color(if has_filter { p.accent } else { p.text_muted }),
                    )
                    .child(
                        div().w(px(155.)).child(
                            Select::new(&session.filter_col_select)
                                .with_size(CONTROL_SIZE)
                                .placeholder(t(Msg::ColumnOrWhere))
                                .menu_width(px(180.)),
                        ),
                    )
                    .child(
                        div().w(px(112.)).child(
                            Select::new(&session.filter_op_select)
                                .with_size(CONTROL_SIZE)
                                .menu_width(px(130.)),
                        ),
                    )
                    .child(
                        div().flex_1().min_w(px(120.)).child(
                            Input::new(&session.content_filter_value)
                                .with_size(CONTROL_SIZE)
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new("cnt-filter-apply")
                            .primary()
                            .xsmall()
                            .loading(content_loading)
                            .label(t(Msg::Filter))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.apply_content_filter(window, cx);
                            })),
                    )
                    .when(has_filter, |el| {
                        el.child(
                            Button::new("cnt-filter-reset")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::RotateCcw).size(px(12.)))
                                .label(t(Msg::Reset))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_content_filter(window, cx);
                                })),
                        )
                    }),
            )
            // Main Virtualized DataTable (scoped non-blocking loading indicator)
            .child({
                let stop = (content_loading && session.active_cancel.is_some()).then(|| {
                    Button::new("cnt-stop-query")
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
                });
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(loading_pane_with_action(
                        "content-rows-loading",
                        content_loading,
                        loaded == 0,
                        t(Msg::LoadingRows),
                        p,
                        stop,
                        DataTable::new(&session.content_table)
                            .stripe(true)
                            .bordered(false)
                            .small(),
                    ))
            })
            // Inline Cell Inspector / Editor bar (appears when a cell is selected — full width!)
            .when_some(selected_cell_info, |el, (label, mode)| {
                let (expand_icon, badge) = match mode {
                    crate::gui::field_editors::FieldEditorMode::Json => {
                        (Lucide::Braces, Some("JSON"))
                    }
                    crate::gui::field_editors::FieldEditorMode::Hex => {
                        (Lucide::Binary, Some("BLOB"))
                    }
                    crate::gui::field_editors::FieldEditorMode::Image => {
                        (Lucide::Image, Some("IMG"))
                    }
                    crate::gui::field_editors::FieldEditorMode::Geometry => {
                        (Lucide::MapPin, Some("GEOM"))
                    }
                    crate::gui::field_editors::FieldEditorMode::Text => (Lucide::Maximize2, None),
                };
                el.child(
                    h_flex()
                        .h(px(34.))
                        .w_full()
                        .px(px(10.))
                        .gap(px(6.))
                        .items_center()
                        .bg(p.surface_subtle)
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .max_w(px(170.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text_secondary)
                                .child(label),
                        )
                        .when_some(badge, |el, tag| {
                            el.child(
                                Button::new("cell-mode-badge")
                                    .outline()
                                    .xsmall()
                                    .icon(Icon::new(expand_icon).size(px(11.)))
                                    .label(tag)
                                    .tooltip(t(Msg::OpenFieldEditor))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_selected_cell_editor(window, cx);
                                    })),
                            )
                        })
                        .child(
                            div().flex_1().min_w(px(140.)).child(
                                Input::new(&session.cell_edit_input).with_size(CONTROL_SIZE),
                            ),
                        )
                        .child(
                            Button::new("cell-save")
                                .primary()
                                .xsmall()
                                .disabled(!session.can_edit_content() || !can_edit_data)
                                .label(t(Msg::Save))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_inline_cell_edit(false, window, cx);
                                })),
                        )
                        .child(
                            Button::new("cell-null")
                                .outline()
                                .xsmall()
                                .disabled(!session.can_edit_content() || !can_edit_data)
                                .label("NULL")
                                .tooltip(t(Msg::SetCellToNull))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_inline_cell_edit(true, window, cx);
                                })),
                        )
                        .child(
                            Button::new("cell-expand")
                                .disabled(!session.can_edit_content())
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(expand_icon).size(px(12.)))
                                .tooltip(t(Msg::OpenFieldEditor))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_selected_cell_editor(window, cx);
                                })),
                        )
                        .child(
                            Button::new("cell-edit-row")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::Pencil).size(px(12.)))
                                .tooltip(t(Msg::EditRow))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_edit_row_modal(window, cx);
                                })),
                        )
                        .child(
                            Button::new("cell-copy")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::Copy).size(px(12.)))
                                .tooltip(t(Msg::CopyCellValue))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.copy_selected_cell(cx);
                                })),
                        ),
                )
            })
            // Minimalist Sequel Ace Content Footer: Row ops + Pagination
            .child(
                h_flex()
                    .h(px(30.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .bg(p.toolbar_bg)
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        Button::new("cnt-add-row")
                            .ghost()
                            .xsmall()
                            .disabled(!session.can_edit_content() || !can_edit_data)
                            .icon(Icon::new(Lucide::Plus).size(px(13.)))
                            .tooltip(t(Msg::InsertRow))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_insert_row_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-edit-row")
                            .ghost()
                            .xsmall()
                            .disabled(!can_edit_rows)
                            .icon(Icon::new(Lucide::Pencil).size(px(12.)))
                            .label(if selected_rows > 1 {
                                t(Msg::BatchEditRows)
                            } else {
                                t(Msg::EditRow)
                            })
                            .tooltip(if selected_rows > 1 {
                                t(Msg::BatchEditRows)
                            } else {
                                t(Msg::EditRow)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_edit_row_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-select-all")
                            .ghost()
                            .xsmall()
                            .label(t(Msg::SelectAll))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_all_content_rows(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-del-row")
                            .ghost()
                            .xsmall()
                            .disabled(selected_rows == 0 || !session.can_edit_content())
                            .icon(Icon::new(Lucide::Minus).size(px(13.)))
                            .tooltip(t(Msg::Delete))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.request_delete_content_rows(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-dup-row")
                            .disabled(!session.can_edit_content())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .tooltip(t(Msg::DuplicateSelectedRow))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.duplicate_selected_row(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-copy-insert")
                            .ghost()
                            .xsmall()
                            .label(t(Msg::CopySql))
                            .tooltip(t(Msg::CopyRowAsInsert))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_selected_row_as_insert(cx);
                            })),
                    )
                    .child(
                        Button::new("cnt-refresh")
                            .ghost()
                            .xsmall()
                            .loading(content_loading)
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .tooltip(t(Msg::ReloadContent))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_content_page(offset, window, cx);
                            })),
                    )
                    .when(selected_rows > 0, |el| {
                        el.child(div().text_size(px(11.)).text_color(p.text_muted).child(tf(
                            Msg::QueryRowsSelected,
                            &[("count", &selected_rows.to_string())],
                        )))
                    })
                    .child(div().flex_1())
                    // Page size selector
                    .child(
                        Button::new("cnt-limit")
                            .ghost()
                            .xsmall()
                            .label(if page == 0 {
                                t(Msg::UnlimitedRows)
                            } else {
                                tf(Msg::LimitPage, &[("page", &page.to_string())]).into()
                            })
                            .tooltip(t(Msg::SettingsTitle))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_settings(cx);
                            })),
                    )
                    .child(div().w(px(1.)).h(px(14.)).bg(p.hairline))
                    // Pagination controls
                    .child(
                        Button::new("cnt-prev")
                            .ghost()
                            .xsmall()
                            .disabled(!has_prev || content_loading)
                            .icon(Icon::new(Lucide::ChevronLeft).size(px(13.)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_content_page(offset.saturating_sub(page), window, cx);
                            })),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .text_size(px(11.))
                            .text_color(p.text_secondary)
                            .child(content_row_range(offset, loaded, session.row_count)),
                    )
                    .child(
                        Button::new("cnt-next")
                            .ghost()
                            .xsmall()
                            .disabled(!has_next || content_loading)
                            .icon(Icon::new(Lucide::ChevronRight).size(px(13.)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_content_page(offset + page, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    // ─── View 3: Relations ──────────────────────────────────────────────────


}
