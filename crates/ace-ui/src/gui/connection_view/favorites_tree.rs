//! Favorites sidebar tree.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::theme::{favorite_tint, Palette};
use crate::i18n::{t, t_str, Msg};
use ace_core::{ConnectionInfo, EngineKind, FavoriteNode};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{
    favorite_drag::{DragConnection, DragGroup, DragLabel},
    favorite_menu,
};
use crate::gui::favorites::{NameAction, Switch};
use gpui_kit::component::{
    menu::{ContextMenuExt, DropdownMenu},
    Disableable as _,
};
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_favorites_sidebar(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = &self.active_tab().draft;
        let query = d
            .inputs
            .favorites_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let selected = d.sidebar_group.or(d.selected_favorite);
        let quick = selected.is_none() && !d.new_connection;
        let app = cx.entity();
        let more = app.clone();
        let mut rows = Vec::new();
        let total: usize = self
            .favorites
            .roots
            .iter()
            .map(FavoriteNode::connection_count)
            .sum();
        let roots = &self.favorites.roots;
        if query.is_empty() {
            for n in roots {
                if matches!(n, FavoriteNode::Group { .. }) {
                    self.favorite_branch(n, 0, p, cx, &mut rows)
                }
            }
            let count = roots
                .iter()
                .filter(|n| matches!(n, FavoriteNode::Connection { .. }))
                .count();
            rows.push(self.folder_row(
                None,
                t_str(Msg::Ungrouped),
                count,
                !self.ungrouped_closed,
                0,
                p,
                cx,
            ));
            if !self.ungrouped_closed {
                for n in roots {
                    if matches!(n, FavoriteNode::Connection { .. }) {
                        self.favorite_branch(n, 1, p, cx, &mut rows)
                    }
                }
            }
        } else {
            for (info, path) in self
                .favorites
                .search_with_paths(&query, t_str(Msg::Ungrouped))
            {
                rows.push(self.connection_row(info, 0, Some(&path), p, cx));
            }
            if rows.is_empty() {
                rows.push(
                    div()
                        .px(px(10.))
                        .py(px(10.))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(t(Msg::NoMatchingFavorites))
                        .into_any_element(),
                );
            }
        }
        let busy = d.connecting || d.testing;
        v_flex()
            .size_full()
            .bg(p.sidebar_bg)
            .child(
                div().px(px(10.)).pt(px(10.)).pb(px(8.)).child(
                    Input::new(&d.inputs.favorites_search)
                        .with_size(CONTROL_SIZE)
                        .cleanable(true)
                        .prefix(
                            Icon::new(Lucide::Search)
                                .size(px(13.))
                                .text_color(p.text_muted),
                        ),
                ),
            )
            .child(
                h_flex()
                    .id("fav-quick-connect")
                    .mx(px(6.))
                    .px(px(10.))
                    .h(px(29.))
                    .gap(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(quick, |el| el.bg(p.selected_bg))
                    .when(!quick, |el| el.hover(|h| h.bg(p.hover_bg)))
                    .on_click(cx.listener(|a, _, w, cx| a.navigate_saved(Switch::Quick, w, cx)))
                    .child(Icon::new(Lucide::Zap).size(px(13.)).text_color(p.accent))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text)
                            .child(t(Msg::QuickConnect)),
                    ),
            )
            .child(
                h_flex()
                    .h(px(32.))
                    .mt(px(5.))
                    .border_t_1()
                    .border_color(p.hairline)
                    .px(px(13.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text_muted)
                    .child(t(Msg::SavedConnections))
                    .child(div().flex_1())
                    .child(total.to_string()),
            )
            .when(self.favorites_error, |el| {
                el.child(
                    div()
                        .px(px(10.))
                        .text_xs()
                        .text_color(p.danger)
                        .child(t(Msg::FavReadError)),
                )
            })
            .child(
                v_flex()
                    .id("saved-connection-list")
                    .track_focus(&self.favorites_focus)
                    .key_context("FavoriteList")
                    .on_key_down(cx.listener(Self::saved_key))
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .flex_shrink_0()
                            .px(px(6.))
                            .pb(px(8.))
                            .gap(px(2.))
                            .children(rows),
                    )
                    .child(
                        div()
                            .id("fav-background")
                            .w_full()
                            .min_h(px(35.))
                            .flex_1()
                            .context_menu(move |m, _, _| favorite_menu::general(m, &app)),
                    ),
            )
            .child(
                h_flex()
                    .h(px(32.))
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
                            .disabled(busy)
                            .icon(Icon::new(Lucide::Plus).size(px(13.)))
                            .tooltip(t(Msg::NewConnection))
                            .on_click(cx.listener(|a, _, w, cx| {
                                let d = &a.active_tab().draft;
                                a.navigate_saved(
                                    Switch::New(d.sidebar_group.or(d.selected_group)),
                                    w,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new("fav-add-group")
                            .ghost()
                            .xsmall()
                            .disabled(self.favorites_error)
                            .icon(Icon::new(Lucide::FolderPlus).size(px(13.)))
                            .tooltip(t(Msg::AddFavoritesGroup))
                            .on_click(cx.listener(|a, _, w, cx| {
                                a.name_dialog(NameAction::Group(None, false), w, cx)
                            })),
                    )
                    .child(
                        Button::new("fav-dup")
                            .ghost()
                            .xsmall()
                            .disabled(
                                d.selected_favorite.is_none() || d.sidebar_group.is_some() || busy,
                            )
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .tooltip(t(Msg::DuplicateSelectedFavorite))
                            .on_click(cx.listener(|a, _, w, cx| {
                                if let Some(id) = a.active_tab().draft.selected_favorite {
                                    a.navigate_saved(Switch::Duplicate(id), w, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("fav-del")
                            .ghost()
                            .xsmall()
                            .disabled(selected.is_none() || busy)
                            .icon(Icon::new(Lucide::Minus).size(px(13.)))
                            .tooltip(t(Msg::RemoveSelectedFavoriteOrGroup))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                if let Some(id) = selected {
                                    a.request_remove_saved(id, cx)
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("fav-more")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::EllipsisVertical).size(px(13.)))
                            .tooltip(t(Msg::FavMore))
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                                favorite_menu::general(m, &more)
                            }),
                    ),
            )
            .into_any_element()
    }

    fn favorite_branch(
        &self,
        node: &FavoriteNode,
        depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
        out: &mut Vec<AnyElement>,
    ) {
        match node {
            FavoriteNode::Connection { info } => {
                out.push(self.connection_row(info, depth, None, p, cx))
            }
            FavoriteNode::Group {
                id,
                name,
                expanded,
                children,
            } => {
                out.push(self.folder_row(
                    Some(*id),
                    name,
                    node.connection_count(),
                    *expanded,
                    depth,
                    p,
                    cx,
                ));
                if *expanded {
                    for child in children {
                        self.favorite_branch(child, depth + 1, p, cx, out)
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn folder_row(
        &self,
        id: Option<Uuid>,
        name: &str,
        count: usize,
        expanded: bool,
        depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.entity();
        let title = name.to_owned();
        let selected = id.is_some() && self.active_tab().draft.sidebar_group == id;
        h_flex()
            .id(SharedString::from(format!("fav-group-{id:?}")))
            .h(px(27.))
            .w_full()
            .pl(px(5. + depth as f32 * 13.))
            .pr(px(8.))
            .gap(px(4.))
            .rounded(px(5.))
            .cursor_pointer()
            .when(selected, |e| e.bg(p.selected_bg))
            .when(!selected, |e| e.hover(|s| s.bg(p.hover_bg)))
            .when_some(id, |e, gid| {
                e.on_drag(DragGroup(gid), move |_, _, _, cx| {
                    cx.new(|_| DragLabel(title.clone()))
                })
                .drag_over::<DragGroup>(move |s, _, _, _| s.bg(p.selected_bg))
                .on_drop(
                    cx.listener(move |a, src: &DragGroup, _, cx| a.drop_on_sibling(src.0, gid, cx)),
                )
            })
            .drag_over::<DragConnection>(move |s, _, _, _| {
                s.bg(p.selected_bg).border_1().border_color(p.accent)
            })
            .when(!expanded, |el| {
                el.on_drag_move(
                    cx.listener(move |a, ev: &DragMoveEvent<DragConnection>, _, cx| {
                        if ev.bounds.contains(&ev.event.position) {
                            if let Some(gid) = id {
                                if matches!(
                                    a.favorites.node(gid),
                                    Some(FavoriteNode::Group {
                                        expanded: false,
                                        ..
                                    })
                                ) {
                                    a.toggle_favorite_group(gid, cx);
                                }
                            } else {
                                a.ungrouped_closed = false;
                                cx.notify();
                            }
                        }
                    }),
                )
            })
            .on_drop(
                cx.listener(move |a, src: &DragConnection, _, cx| {
                    a.move_saved(src.0, id, None, cx)
                }),
            )
            .on_click(cx.listener(move |a, _, w, cx| {
                w.focus(&a.favorites_focus, cx);
                if let Some(gid) = id {
                    a.active_tab_mut().draft.sidebar_group = Some(gid);
                    if !expanded {
                        a.toggle_favorite_group(gid, cx);
                    }
                    cx.notify();
                } else {
                    a.ungrouped_closed = !a.ungrouped_closed;
                    cx.notify();
                }
            }))
            .context_menu(move |menu, _, _| favorite_menu::group(menu, &app, id))
            .child(
                div()
                    .id(SharedString::from(format!("expand-{id:?}")))
                    .p(px(3.))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(gid) = id {
                            a.toggle_favorite_group(gid, cx)
                        } else {
                            a.ungrouped_closed = !a.ungrouped_closed;
                            cx.notify();
                        }
                    }))
                    .child(
                        Icon::new(if expanded {
                            Lucide::ChevronDown
                        } else {
                            Lucide::ChevronRight
                        })
                        .size(px(12.))
                        .text_color(p.text_muted),
                    ),
            )
            .child(
                Icon::new(if expanded {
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
                    .text_color(p.text_secondary)
                    .child(name.to_owned()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    fn connection_row(
        &self,
        info: &ConnectionInfo,
        depth: usize,
        path: Option<&str>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = info.id;
        let app = cx.entity();
        let color = info.color_index;
        let draft = &self.active_tab().draft;
        let selected = draft.selected_favorite == Some(id) && draft.sidebar_group.is_none();
        let name = if info.name.trim().is_empty() {
            info.display_host().to_string()
        } else {
            info.name.clone()
        };
        let label = name.clone();
        let tint = favorite_tint(color);
        let badge = match info.engine {
            EngineKind::Mysql => None,
            EngineKind::MariaDb => Some(t_str(Msg::EngineMariaDb)),
            EngineKind::Postgres => Some(t_str(Msg::EnginePostgres)),
            EngineKind::Kingbase => Some(t_str(Msg::EngineBadgeKingbase)),
            EngineKind::Oracle => Some(t_str(Msg::EngineOracle)),
            EngineKind::Sqlite => Some(t_str(Msg::EngineSqlite)),
        };

        h_flex()
            .id(SharedString::from(format!("fav-item-{id}")))
            .h(px(if path.is_some() { 43. } else { 27. }))
            .w_full()
            .pl(px(10. + depth as f32 * 14.))
            .pr(px(8.))
            .gap(px(7.))
            .items_center()
            .rounded(px(5.))
            .cursor_pointer()
            .when(selected, |el| el.bg(p.selected_bg))
            .when(!selected, |el| el.hover(|h| h.bg(p.hover_bg)))
            .on_click(cx.listener(move |a, ev: &ClickEvent, w, cx| {
                w.focus(&a.favorites_focus, cx);
                a.navigate_saved(Switch::Open(id, ev.click_count() >= 2), w, cx);
            }))
            .when(path.is_none(), |el| {
                el.on_drag(DragConnection(id), move |_, _, _, cx| {
                    cx.new(|_| DragLabel(label.clone()))
                })
                .drag_over::<DragConnection>(move |s, _, _, _| s.bg(p.selected_bg))
                .on_drop(cx.listener(move |a, src: &DragConnection, _, cx| {
                    a.drop_on_sibling(src.0, id, cx)
                }))
            })
            .context_menu(move |menu, w, cx| {
                favorite_menu::connection(menu, &app, id, color, w, cx)
            })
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
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(name),
                    )
                    .when_some(path, |el, path| {
                        el.child(
                            div()
                                .text_size(px(10.))
                                .text_color(p.text_muted)
                                .text_ellipsis()
                                .overflow_hidden()
                                .child(path.to_owned()),
                        )
                    }),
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
