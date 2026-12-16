//! Structure view.

use crate::gui::loading::loading_pane;
use crate::gui::root::AceApp;
use crate::gui::state::{ObjectAction, WorkspaceSession};
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{resizable_panel, v_resizable};
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::*;

use super::super::widgets::{empty_view, section_header};

impl AceApp {
    pub(crate) fn render_structure_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if session.selected_table.is_none() {
            return empty_view(t(Msg::SelectTableToInspectStructure), p);
        }
        let col_count = session
            .table_meta
            .as_ref()
            .map(|m| m.columns.len())
            .unwrap_or(0);
        let idx_count = session
            .table_meta
            .as_ref()
            .map(|m| m.indexes.len())
            .unwrap_or(0);

        let struct_loading = session.loading.structure();
        let can_edit_structure = session.can_perform_on_selected(ObjectAction::EditStructure);

        let columns_pane = v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(section_header(
                t(Msg::Columns),
                Some(format!("{col_count}")),
                p,
            ))
            .child(
                div().flex_1().min_h_0().w_full().child(loading_pane(
                    "structure-cols-loading",
                    struct_loading,
                    col_count == 0,
                    t(Msg::LoadingStructure),
                    p,
                    DataTable::new(&session.structure_table)
                        .stripe(true)
                        .bordered(false)
                        .small(),
                )),
            )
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
                        Button::new("str-add-col")
                            .ghost()
                            .xsmall()
                            .disabled(!session.supports_gui_mutations() || !can_edit_structure)
                            .icon(Icon::new(Lucide::Plus).size(px(12.)))
                            .label(t(Msg::AddColumn))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_column_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("str-edit-col")
                            .ghost()
                            .xsmall()
                            .disabled(struct_loading || !can_edit_structure)
                            .icon(Icon::new(Lucide::Pencil).size(px(12.)))
                            .label(t(Msg::Edit))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_edit_selected_column_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("str-drop-col")
                            .ghost()
                            .xsmall()
                            .disabled(!session.supports_gui_mutations() || !can_edit_structure)
                            .icon(Icon::new(Lucide::Minus).size(px(12.)))
                            .label(t(Msg::Drop))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_drop_selected_column(cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("str-refresh")
                            .ghost()
                            .xsmall()
                            .loading(struct_loading)
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .tooltip(t(Msg::ReloadTableStructure))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reload_selected_table(window, cx);
                            })),
                    ),
            );

        let indexes_pane = v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(section_header(
                t(Msg::Indexes),
                Some(format!("{idx_count}")),
                p,
            ))
            .child(
                div().flex_1().min_h_0().w_full().child(loading_pane(
                    "structure-idx-loading",
                    struct_loading,
                    idx_count == 0,
                    t(Msg::LoadingIndexes),
                    p,
                    DataTable::new(&session.index_table)
                        .stripe(true)
                        .bordered(false)
                        .small(),
                )),
            )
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
                        Button::new("idx-add")
                            .ghost()
                            .xsmall()
                            .disabled(!session.supports_gui_mutations() || !can_edit_structure)
                            .icon(Icon::new(Lucide::Plus).size(px(12.)))
                            .label(t(Msg::AddIndex))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_index_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("idx-drop")
                            .ghost()
                            .xsmall()
                            .disabled(!session.supports_gui_mutations() || !can_edit_structure)
                            .icon(Icon::new(Lucide::Minus).size(px(12.)))
                            .label(t(Msg::Drop))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_drop_selected_index(cx);
                            })),
                    ),
            );

        div()
            .size_full()
            .child(
                v_resizable("structure-split")
                    .child(resizable_panel().child(columns_pane))
                    .child(
                        resizable_panel()
                            .size(px(210.))
                            .size_range(px(110.)..px(420.))
                            .child(indexes_pane),
                    ),
            )
            .into_any_element()
    }

    // ─── View 2: Content ────────────────────────────────────────────────────


}
