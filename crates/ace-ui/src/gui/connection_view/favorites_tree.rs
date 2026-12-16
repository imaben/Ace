//! Favorites sidebar tree.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::theme::{favorite_tint, Palette};
use crate::i18n::{t, t_str, Msg};
use ace_core::{
    ConnectionInfo, EngineKind,
    FavoriteNode,
};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_favorites_sidebar(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let draft = &self.active_tab().draft;
        let search = draft.inputs.favorites_search.read(cx).value().to_string();
        let search_trimmed = search.trim();
        let selected_fav = draft.selected_favorite;
        let selected_group = draft.selected_group;

        let mut list_items: Vec<AnyElement> = Vec::new();

        // Quick Connect row
        let qc_selected = selected_fav.is_none() && selected_group.is_none();
        list_items.push(
            h_flex()
                .id("fav-quick-connect")
                .h(px(28.))
                .w_full()
                .px(px(10.))
                .gap(px(8.))
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .when(qc_selected, |el| el.bg(p.selected_bg))
                .when(!qc_selected, |el| el.hover(|h| h.bg(p.hover_bg)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.quick_connect_blank(window, cx);
                }))
                .child(
                    Icon::new(Lucide::Zap)
                        .size(px(13.))
                        .text_color(if qc_selected { p.accent } else { p.text_muted }),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(t(Msg::QuickConnect)),
                )
                .into_any_element(),
        );

        // Separator hairline
        list_items.push(
            div()
                .w_full()
                .h(px(1.))
                .my(px(4.))
                .bg(p.hairline)
                .into_any_element(),
        );

        if search_trimmed.is_empty() {
            // Hierarchical tree with collapsible groups
            for node in &self.favorites.roots {
                self.push_favorite_node(
                    node,
                    0,
                    selected_fav,
                    selected_group,
                    p,
                    cx,
                    &mut list_items,
                );
            }
        } else {
            // Filtered flat search results
            let matches = self.favorites.search(search_trimmed);
            if matches.is_empty() {
                list_items.push(
                    div()
                        .px(px(10.))
                        .py(px(12.))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(t(Msg::NoMatchingFavorites))
                        .into_any_element(),
                );
            } else {
                for fav in matches {
                    list_items.push(self.render_favorite_leaf(fav, 0, selected_fav, p, cx));
                }
            }
        }

        v_flex()
            .size_full()
            .bg(p.sidebar_bg)
            // Search header
            .child(
                div().px(px(10.)).pt(px(10.)).pb(px(8.)).child(
                    Input::new(&draft.inputs.favorites_search)
                        .with_size(CONTROL_SIZE)
                        .cleanable(true)
                        .prefix(
                            Icon::new(Lucide::Search)
                                .size(px(13.))
                                .text_color(p.text_muted),
                        ),
                ),
            )
            // Scrollable favorites list
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .px(px(6.))
                            .pb(px(8.))
                            .gap(px(2.))
                            .children(list_items),
                    ),
            )
            // Minimalist Sequel Ace bottom footer bar
            .child(
                h_flex()
                    .h(px(30.))
                    .w_full()
                    .px(px(6.))
                    .gap(px(2.))
                    .items_center()
                    .bg(p.sidebar_bg)
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        Button::new("fav-add")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Plus).size(px(13.)))
                            .tooltip(t(Msg::SaveCurrentConnectionToFavorites))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_current_favorite(cx);
                            })),
                    )
                    .child(
                        Button::new("fav-add-group")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::FolderPlus).size(px(13.)))
                            .tooltip(t(Msg::AddFavoritesGroup))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_new_group_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("fav-dup")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .tooltip(t(Msg::DuplicateSelectedFavorite))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.duplicate_selected_favorite(window, cx);
                            })),
                    )
                    .child(
                        Button::new("fav-del")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Minus).size(px(13.)))
                            .tooltip(t(Msg::RemoveSelectedFavoriteOrGroup))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_delete_selected_favorite(cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("fav-plist")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Download).size(px(12.)))
                            .tooltip(t(Msg::ImportExportSequelAceFavorites))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_favorites_plist_modal(window, cx);
                            })),
                    )
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_favorite_node(
        &self,
        node: &FavoriteNode,
        depth: usize,
        selected_fav: Option<uuid::Uuid>,
        selected_group: Option<uuid::Uuid>,
        p: Palette,
        cx: &mut Context<Self>,
        out: &mut Vec<AnyElement>,
    ) {
        match node {
            FavoriteNode::Group {
                id,
                name,
                children,
                expanded,
            } => {
                let group_id = *id;
                let is_expanded = *expanded;
                let is_selected = selected_group == Some(group_id);
                let indent = px((depth as f32) * 14.0 + 6.0);

                out.push(
                    h_flex()
                        .id(SharedString::from(format!("fav-grp-{group_id}")))
                        .h(px(26.))
                        .w_full()
                        .pl(indent)
                        .pr(px(8.))
                        .gap(px(5.))
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(is_selected, |el| el.bg(p.selected_bg))
                        .when(!is_selected, |el| el.hover(|h| h.bg(p.hover_bg)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_favorite_group(group_id, cx);
                        }))
                        .child(
                            Icon::new(if is_expanded {
                                Lucide::ChevronDown
                            } else {
                                Lucide::ChevronRight
                            })
                            .size(px(12.))
                            .text_color(p.text_muted),
                        )
                        .child(
                            Icon::new(if is_expanded {
                                Lucide::FolderOpen
                            } else {
                                Lucide::Folder
                            })
                            .size(px(13.))
                            .text_color(p.text_muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text_secondary)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_disabled)
                                .child(format!("{}", children.len())),
                        )
                        .into_any_element(),
                );

                if is_expanded {
                    for child in children {
                        self.push_favorite_node(
                            child,
                            depth + 1,
                            selected_fav,
                            selected_group,
                            p,
                            cx,
                            out,
                        );
                    }
                }
            }
            FavoriteNode::Connection { info } => {
                out.push(self.render_favorite_leaf(info, depth, selected_fav, p, cx));
            }
        }
    }

    pub(crate) fn render_favorite_leaf(
        &self,
        info: &ConnectionInfo,
        depth: usize,
        selected_fav: Option<uuid::Uuid>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info_clone = info.clone();
        let selected = selected_fav == Some(info.id);
        let name = if info.name.trim().is_empty() {
            info.display_host().to_string()
        } else {
            info.name.clone()
        };
        let indent = px((depth as f32) * 14.0 + 10.0);
        let tint = favorite_tint(info.color_index);
        let badge = match info.engine {
            EngineKind::Mysql => None,
            EngineKind::MariaDb => Some(t_str(Msg::EngineMariaDb)),
            EngineKind::Postgres => Some(t_str(Msg::EnginePostgres)),
            EngineKind::Kingbase => Some(t_str(Msg::EngineBadgeKingbase)),
            EngineKind::Oracle => Some(t_str(Msg::EngineOracle)),
            EngineKind::Sqlite => Some(t_str(Msg::EngineSqlite)),
        };

        h_flex()
            .id(SharedString::from(format!("fav-item-{}", info.id)))
            .h(px(27.))
            .w_full()
            .pl(indent)
            .pr(px(8.))
            .gap(px(7.))
            .items_center()
            .rounded(px(5.))
            .cursor_pointer()
            .when(selected, |el| el.bg(p.selected_bg))
            .when(!selected, |el| el.hover(|h| h.bg(p.hover_bg)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                this.load_favorite(&info_clone, window, cx);
                if ev.click_count() >= 2 {
                    this.connect_active_tab(window, cx);
                }
            }))
            .child(match tint {
                Some(c) => div()
                    .size(px(8.))
                    .rounded(px(4.))
                    .bg(c)
                    .flex_shrink_0()
                    .into_any_element(),
                None => Icon::new(Lucide::Database)
                    .size(px(12.))
                    .text_color(p.text_muted)
                    .into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_xs()
                    .text_color(p.text)
                    .child(name),
            )
            .when_some(badge, |el, b| {
                el.child(
                    div()
                        .px(px(4.))
                        .py(px(1.))
                        .rounded(px(3.))
                        .bg(p.surface_subtle)
                        .text_color(p.text_muted)
                        .text_size(px(10.))
                        .child(b),
                )
            })
            .into_any_element()
    }

}
