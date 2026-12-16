//! Connection screen layout.

use crate::gui::root::AceApp;
use crate::gui::theme::Palette;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_connection_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::for_app(cx);
        let sidebar = self.render_favorites_sidebar(p, cx);
        let form = self.render_connection_form(p, cx);

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(p.window_bg)
            .child(
                h_resizable("conn-split")
                    .child(
                        resizable_panel()
                            .size(px(230.))
                            .size_range(px(175.)..px(380.))
                            .child(sidebar),
                    )
                    .child(resizable_panel().child(form)),
            )
            .into_any_element()
    }
}
