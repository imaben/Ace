//! Relations view.

use crate::gui::loading::loading_pane;
use crate::gui::root::AceApp;
use crate::gui::state::WorkspaceSession;
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::*;

use super::super::widgets::{empty_view, section_header};

impl AceApp {
    pub(crate) fn render_relations_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if session.selected_table.is_none() {
            return empty_view(t(Msg::SelectTableForRelations), p);
        }
        let count = session
            .table_meta
            .as_ref()
            .map(|m| m.foreign_keys.len())
            .unwrap_or(0);
        let struct_loading = session.loading.structure();

        v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(section_header(
                t(Msg::ForeignKeyRelations),
                Some(format!("{count}")),
                p,
            ))
            .child(
                div().flex_1().min_h_0().w_full().child(loading_pane(
                    "relations-loading",
                    struct_loading,
                    count == 0,
                    t(Msg::LoadingRelations),
                    p,
                    DataTable::new(&session.relation_table)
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
                        Button::new("rel-add")
                            .disabled(!session.supports_gui_mutations())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Plus).size(px(12.)))
                            .label(t(Msg::AddRelation))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_foreign_key_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("rel-drop")
                            .disabled(!session.supports_gui_mutations())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Minus).size(px(12.)))
                            .label(t(Msg::Drop))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_drop_selected_relation(cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("rel-refresh")
                            .ghost()
                            .xsmall()
                            .loading(struct_loading)
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reload_selected_table(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    // ─── View 4: Triggers ───────────────────────────────────────────────────


}
