//! Full-tab sync workspace layout.

use crate::gui::root::AceApp;
use crate::gui::theme::Palette;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::v_flex;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_sync_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab_id = self.active_tab().id;
        self.refresh_sync_endpoints_if_needed(tab_id, window, cx);

        let p = Palette::for_app(cx);
        let Some(s) = self.sync_by_tab(tab_id) else {
            return div().flex_1().bg(p.window_bg).into_any_element();
        };

        let header = self.render_sync_header(tab_id, s, p, cx);
        let control_bar = self.render_sync_controls(tab_id, s, p, cx);
        let left_pane = self.render_sync_table_list(tab_id, s, p, cx);
        let right_pane = self.render_sync_detail_pane(tab_id, s, p, cx);
        let footer = self.render_sync_footer(tab_id, s, p, cx);

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(p.window_bg)
            .child(header)
            .child(control_bar)
            .child(
                div().flex_1().min_h_0().w_full().child(
                    h_resizable("sync-workspace-split")
                        .child(
                            resizable_panel()
                                .size(px(276.))
                                .size_range(px(210.)..px(440.))
                                .child(left_pane),
                        )
                        .child(resizable_panel().child(right_pane)),
                ),
            )
            .child(footer)
            .into_any_element()
    }
}
