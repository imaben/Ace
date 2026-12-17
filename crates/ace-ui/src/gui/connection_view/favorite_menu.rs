//! Menus use the clicked ID, never an unrelated form selection.
use crate::gui::{
    favorites::{NameAction, Switch},
    root::AceApp,
    theme::favorite_tint,
};
use crate::i18n::{t, t_str, Msg};
use gpui_kit::component::{
    button::Button,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
    Sizable as _,
};
use gpui_kit::*;
use uuid::Uuid;

fn item(
    app: &Entity<AceApp>,
    label: impl Into<SharedString>,
    action: impl Fn(&mut AceApp, &mut Window, &mut Context<AceApp>) + 'static,
) -> PopupMenuItem {
    let app = app.clone();
    PopupMenuItem::new(label).on_click(move |_, w, cx| {
        app.update(cx, |a, cx| {
            if a.modal.is_none() {
                action(a, w, cx);
            }
        })
    })
}

pub(super) fn general(menu: PopupMenu, app: &Entity<AceApp>) -> PopupMenu {
    menu.item(item(app, t(Msg::NewConnection), |a, w, cx| {
        a.navigate_saved(Switch::New(None), w, cx)
    }))
    .item(item(app, t(Msg::FavNewGroup), |a, w, cx| {
        a.name_dialog(NameAction::Group(None, false), w, cx)
    }))
    .separator()
    .item(item(app, t(Msg::FavExpand), |a, _, cx| {
        a.expand_favorites(true, cx)
    }))
    .item(item(app, t(Msg::FavCollapse), |a, _, cx| {
        a.expand_favorites(false, cx)
    }))
    .separator()
    .item(item(
        app,
        t(Msg::ImportExportSequelAceFavorites),
        |a, w, cx| a.open_favorites_plist_modal(w, cx),
    ))
}

pub(super) fn group(menu: PopupMenu, app: &Entity<AceApp>, id: Option<Uuid>) -> PopupMenu {
    let mut menu = menu.item(item(app, t(Msg::NewConnection), move |a, w, cx| {
        a.navigate_saved(Switch::New(id), w, cx)
    }));
    if let Some(id) = id {
        menu = menu
            .item(item(app, t(Msg::FavNewChild), move |a, w, cx| {
                a.name_dialog(NameAction::Group(Some(id), false), w, cx)
            }))
            .item(item(app, t(Msg::Rename), move |a, w, cx| {
                a.name_dialog(NameAction::Rename(id), w, cx)
            }))
            .item(item(app, t(Msg::Delete), move |a, _, cx| {
                a.request_remove_saved(id, cx)
            }));
    }
    menu.separator()
        .item(item(app, t(Msg::FavExpand), |a, _, cx| {
            a.expand_favorites(true, cx)
        }))
        .item(item(app, t(Msg::FavCollapse), |a, _, cx| {
            a.expand_favorites(false, cx)
        }))
}

fn destinations(
    mut menu: PopupMenu,
    app: &Entity<AceApp>,
    id: Option<Uuid>,
    cx: &mut App,
) -> PopupMenu {
    let state = app.read(cx);
    let parent = match id {
        Some(i) => state.favorites.parent_of(i),
        None => state.active_tab().draft.selected_group,
    };
    let groups = state.favorites.groups();
    for (dest, name) in std::iter::once((None, t_str(Msg::Ungrouped).to_owned()))
        .chain(groups.into_iter().map(|(i, s)| (Some(i), s)))
    {
        menu = menu.item(
            item(app, name, move |a, _, cx| {
                if let Some(id) = id {
                    if a.favorites.parent_of(id) != dest {
                        a.move_saved(id, dest, None, cx);
                    }
                } else {
                    let d = &mut a.active_tab_mut().draft;
                    d.selected_group = dest;
                    d.sidebar_group = None;
                    cx.notify();
                }
            })
            .checked(parent == dest),
        );
    }
    if id.is_none() {
        menu = menu
            .separator()
            .item(item(app, t(Msg::FavNewGroup), |a, w, cx| {
                a.name_dialog(NameAction::Group(None, true), w, cx)
            }));
    }
    menu
}

pub(super) fn connection(
    menu: PopupMenu,
    app: &Entity<AceApp>,
    id: Uuid,
    color: i32,
    w: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let dest = app.clone();
    let colors = app.clone();
    menu.item(item(app, t(Msg::Connect), move |a, w, cx| {
        a.navigate_saved(Switch::Open(id, true), w, cx)
    }))
    .item(item(app, t(Msg::FavNewTab), move |a, w, cx| {
        if a.modal.is_none() {
            a.new_tab(w, cx);
            a.run_saved_action(Switch::Open(id, true), w, cx);
        }
    }))
    .separator()
    .item(item(app, t(Msg::Edit), move |a, w, cx| {
        a.navigate_saved(Switch::Open(id, false), w, cx)
    }))
    .item(item(app, t(Msg::Rename), move |a, w, cx| {
        a.navigate_saved(Switch::Rename(id), w, cx)
    }))
    .item(item(
        app,
        t(Msg::DuplicateSelectedFavorite),
        move |a, w, cx| a.navigate_saved(Switch::Duplicate(id), w, cx),
    ))
    .submenu(t(Msg::FavMove), w, cx, move |menu, _, cx| {
        destinations(menu, &dest, Some(id), cx)
    })
    .submenu(t(Msg::FavSetColor), w, cx, move |mut menu, _, _| {
        for (i, msg) in [
            Msg::FavNoColor,
            Msg::FavRed,
            Msg::FavOrange,
            Msg::FavYellow,
            Msg::FavGreen,
            Msg::FavBlue,
            Msg::FavPurple,
            Msg::FavGray,
        ]
        .into_iter()
        .enumerate()
        {
            let index = i as i32 - 1;
            let mut choice = item(&colors, t(msg), move |a, w, cx| {
                a.navigate_saved(Switch::Color(id, index), w, cx)
            })
            .checked(color == index);
            if let Some(c) = favorite_tint(index) {
                choice = choice.icon(
                    gpui_kit::component::Icon::new(gpui_kit::assets::IconName::Circle)
                        .text_color(c),
                );
            }
            menu = menu.item(choice);
        }
        menu
    })
    .separator()
    .item(item(app, t(Msg::Delete), move |a, _, cx| {
        a.request_remove_saved(id, cx)
    }))
}

impl AceApp {
    pub(super) fn group_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity();
        let group = self.active_tab().draft.selected_group;
        let label = self
            .favorites
            .groups()
            .into_iter()
            .find(|(id, _)| Some(*id) == group)
            .map(|(_, s)| s)
            .unwrap_or_else(|| t_str(Msg::Ungrouped).into());
        Button::new("fav-group-picker")
            .small()
            .w_full()
            .label(label)
            .icon(
                gpui_kit::component::Icon::new(gpui_kit::assets::IconName::ChevronsUpDown)
                    .size(px(12.)),
            )
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                destinations(menu, &app, None, cx)
            })
            .into_any_element()
    }

    pub(super) fn saved_key(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() || !self.favorites_focus.is_focused(w) {
            return;
        }
        let d = &self.active_tab().draft;
        let group = d.sidebar_group;
        let connection = d.selected_favorite;
        let Some(id) = group.or(connection) else {
            return;
        };
        let key = ev.keystroke.key.as_str();
        let m = ev.keystroke.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if m.alt || m.shift || ev.is_held {
            return;
        }
        match (key, primary) {
            ("f2", false) if group.is_some() => self.name_dialog(NameAction::Rename(id), w, cx),
            ("f2", false) => self.navigate_saved(Switch::Rename(id), w, cx),
            ("delete", false) => self.request_remove_saved(id, cx),
            ("d", true) if group.is_none() => self.navigate_saved(Switch::Duplicate(id), w, cx),
            ("enter", false) if group.is_some() => self.toggle_favorite_group(id, cx),
            ("enter", false) => self.navigate_saved(Switch::Open(id, true), w, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}
