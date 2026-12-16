//! Triggers view.

use crate::gui::loading::loading_pane;
use crate::gui::root::AceApp;
use crate::gui::state::WorkspaceSession;
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, t_str, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{resizable_panel, v_resizable};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::*;

use super::super::widgets::{empty_view, section_header};

impl AceApp {
    pub(crate) fn render_triggers_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if session.selected_table.is_none() {
            return empty_view(t(Msg::SelectTableForTriggers), p);
        }
        let selected_stmt = session
            .selected_trigger_row
            .and_then(|i| session.triggers.get(i))
            .map(|t| t.statement.clone())
            .unwrap_or_else(|| t_str(Msg::SelectTriggerToViewDefinition).to_string());
        let struct_loading = session.loading.structure();

        let top = v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(section_header(
                t(Msg::TabTriggers),
                Some(format!("{}", session.triggers.len())),
                p,
            ))
            .child(
                div().flex_1().min_h_0().w_full().child(loading_pane(
                    "triggers-loading",
                    struct_loading,
                    session.triggers.is_empty(),
                    t(Msg::LoadingTriggers),
                    p,
                    DataTable::new(&session.trigger_table)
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
                        Button::new("trg-add")
                            .disabled(!session.supports_gui_mutations())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Plus).size(px(12.)))
                            .label(t(Msg::AddTrigger))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_trigger_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("trg-drop")
                            .disabled(!session.supports_gui_mutations())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Minus).size(px(12.)))
                            .label(t(Msg::Drop))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_drop_selected_trigger(cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("trg-refresh")
                            .ghost()
                            .xsmall()
                            .loading(struct_loading)
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reload_selected_table(window, cx);
                            })),
                    ),
            );

        let preview = v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(section_header(t(Msg::TriggerStatement), None, p))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(12.))
                    .bg(p.code_bg)
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .text_xs()
                            .font_family("Menlo")
                            .text_color(p.text)
                            .child(selected_stmt),
                    ),
            );

        div()
            .size_full()
            .child(
                v_resizable("triggers-split")
                    .child(resizable_panel().child(top))
                    .child(
                        resizable_panel()
                            .size(px(170.))
                            .size_range(px(90.)..px(360.))
                            .child(preview),
                    ),
            )
            .into_any_element()
    }

    // ─── View 5: Table Info ─────────────────────────────────────────────────


}
