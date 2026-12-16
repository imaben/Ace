//! Workspace screen layout and active view dispatch.

use crate::gui::root::AceApp;
use crate::gui::state::WorkspaceSession;
use crate::gui::theme::{favorite_tint, Palette};
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::views::MainViewTab;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_workspace_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::for_app(cx);
        let Some(session) = self.active_tab().session.as_ref() else {
            return div().flex_1().bg(p.window_bg).into_any_element();
        };

        let tint = favorite_tint(session.info.color_index);
        let console_open = session.console_open;

        let toolbar = self.render_workspace_toolbar(session, p, cx);
        let sidebar = self.render_tables_sidebar(session, p, cx);
        let main_view = self.render_active_view(session, p, cx);

        let right_pane: AnyElement = if console_open {
            let console_pane = self.render_console_drawer(session, p, cx);
            v_resizable("workspace-console-split")
                .child(resizable_panel().child(main_view))
                .child(
                    resizable_panel()
                        .size(px(190.))
                        .size_range(px(110.)..px(420.))
                        .child(console_pane),
                )
                .into_any_element()
        } else {
            main_view
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(p.window_bg)
            .when_some(tint, |el, c| el.child(div().w_full().h(px(2.5)).bg(c)))
            .child(toolbar)
            .child(
                div().flex_1().min_h_0().w_full().child(
                    h_resizable("workspace-main-split")
                        .child(
                            resizable_panel()
                                .size(px(228.))
                                .size_range(px(160.)..px(380.))
                                .child(sidebar),
                        )
                        .child(resizable_panel().child(right_pane)),
                ),
            )
            .into_any_element()
    }

    pub(super) fn render_active_view(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match session.main_tab {
            MainViewTab::Structure => self.render_structure_view(session, p, cx),
            MainViewTab::Content => self.render_content_view(session, p, cx),
            MainViewTab::Relations => self.render_relations_view(session, p, cx),
            MainViewTab::Triggers => self.render_triggers_view(session, p, cx),
            MainViewTab::TableInfo => self.render_table_info_view(session, p, cx),
            MainViewTab::CustomQuery => self.render_query_view(session, p, cx),
        }
    }

    // ─── View 1: Structure ──────────────────────────────────────────────────


}
