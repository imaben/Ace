use crate::gui::root::{new_input, read_input_val, AceApp};
use crate::gui::state::ModalState;
use crate::i18n::{t, tf, Msg};
use ace_core::FavoriteNode;
use gpui_kit::*;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub enum Switch {
    Quick,
    New(Option<Uuid>),
    Open(Uuid, bool),
    Duplicate(Uuid),
    Rename(Uuid),
    Color(Uuid, i32),
}

#[derive(Clone, Copy)]
pub enum NameAction {
    Group(Option<Uuid>, bool),
    Rename(Uuid),
    Copy(Uuid),
    SaveAs,
}

impl AceApp {
    pub(crate) fn navigate_saved(
        &mut self,
        action: Switch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = &self.active_tab().draft;
        if d.connecting || d.testing || self.modal.is_some() {
            return;
        }
        if let Switch::Open(id, connect) = action {
            if d.selected_favorite == Some(id) && !d.stale {
                self.active_tab_mut().draft.sidebar_group = None;
                if connect {
                    self.connect_active_tab(window, cx);
                }
                cx.notify();
                return;
            }
        }
        if d.changed(cx) {
            self.modal = Some(ModalState::FavoriteSwitch(action));
            cx.notify();
            return;
        }
        self.run_saved_action(action, window, cx);
    }

    pub(crate) fn run_saved_action(
        &mut self,
        action: Switch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Switch::Quick => self.quick_connect_blank(window, cx),
            Switch::New(parent) => {
                self.quick_connect_blank(window, cx);
                let d = &mut self.active_tab_mut().draft;
                d.selected_group = parent;
                d.new_connection = true;
                d.mark_clean(cx);
                d.inputs
                    .name
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            Switch::Open(id, connect) => {
                if let Some(FavoriteNode::Connection { info }) = self.favorites.node(id).cloned() {
                    self.load_favorite(&info, window, cx);
                    if connect {
                        self.connect_active_tab(window, cx);
                    }
                }
            }
            Switch::Duplicate(id) => self.name_dialog(NameAction::Copy(id), window, cx),
            Switch::Rename(id) => self.name_dialog(NameAction::Rename(id), window, cx),
            Switch::Color(id, color) => {
                let mut next = self.favorites.clone();
                if let Some(FavoriteNode::Connection { info }) = next.find_mut(id) {
                    info.color_index = color;
                    if self.persist_tree(next, cx) {
                        self.run_saved_action(Switch::Open(id, false), window, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn name_dialog(
        &mut self,
        action: NameAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let initial = match action {
            NameAction::Group(..) => String::new(),
            NameAction::Rename(id) => self
                .favorites
                .node(id)
                .map(|n| n.name().to_string())
                .unwrap_or_default(),
            NameAction::Copy(id) => tf(
                Msg::FavCopy,
                &[(
                    "name",
                    self.favorites
                        .node(id)
                        .map(|n| n.name())
                        .unwrap_or_default(),
                )],
            ),
            NameAction::SaveAs => tf(
                Msg::FavCopy,
                &[(
                    "name",
                    &read_input_val(&self.active_tab().draft.inputs.name, cx),
                )],
            ),
        };
        let name = new_input(window, cx, initial, t(Msg::Name), false);
        self._modal_subscriptions = vec![cx.subscribe_in(&name, window, |a, _, event, w, cx| {
            if matches!(
                event,
                gpui_kit::component::input::InputEvent::PressEnter { .. }
            ) && matches!(a.modal, Some(ModalState::FavoriteName { .. }))
            {
                a.finish_name(w, cx);
            }
        })];
        name.update(cx, |i, cx| i.focus(window, cx));
        self.modal = Some(ModalState::FavoriteName {
            name,
            action,
            invalid: false,
        });
        cx.notify();
    }

    pub(crate) fn finish_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::FavoriteName { name, action, .. }) = self.modal.take() else {
            return;
        };
        cx.notify();
        let value = read_input_val(&name, cx).trim().to_string();
        let mut next = self.favorites.clone();
        let group = match action {
            NameAction::Group(parent, _) => Some((parent, None)),
            NameAction::Rename(id) if matches!(next.node(id), Some(FavoriteNode::Group { .. })) => {
                Some((next.parent_of(id), Some(id)))
            }
            _ => None,
        };
        let duplicate = group.is_some_and(|(parent, skip)| {
            next.groups().iter().any(|(id, _)| {
                Some(*id) != skip
                    && next.parent_of(*id) == parent
                    && next
                        .node(*id)
                        .is_some_and(|n| n.name().eq_ignore_ascii_case(&value))
            })
        });
        let reserved = group.is_some_and(|(parent, _)| parent.is_none())
            && (value.eq_ignore_ascii_case("ungrouped") || value == "未分组");
        if value.is_empty() || duplicate || reserved {
            self.modal = Some(ModalState::FavoriteName {
                name,
                action,
                invalid: true,
            });
            cx.notify();
            return;
        }
        let open = match action {
            NameAction::SaveAs => {
                self.save_connection(Some(value), window, cx);
                return;
            }
            NameAction::Group(parent, assign) => {
                let node = FavoriteNode::group(value);
                let id = node.id();
                if next.insert_into(parent, node).is_none() {
                    self.favorite_error(Msg::FavMissing, cx);
                    return;
                }
                if self.persist_tree(next, cx) {
                    let d = &mut self.active_tab_mut().draft;
                    crate::gui::root::set_input_val(&d.inputs.favorites_search, "", window, cx);
                    if assign {
                        d.selected_group = Some(id)
                    } else {
                        d.sidebar_group = Some(id)
                    }
                }
                return;
            }
            NameAction::Copy(id) => {
                let Some(new) = next.duplicate_connection(id) else {
                    return;
                };
                if let Some(FavoriteNode::Connection { info }) = next.find_mut(new) {
                    info.name = value
                }
                Some(new)
            }
            NameAction::Rename(id) => match next.find_mut(id) {
                Some(FavoriteNode::Group { name, .. }) => {
                    *name = value;
                    None
                }
                Some(FavoriteNode::Connection { info }) => {
                    info.name = value;
                    Some(id)
                }
                None => return,
            },
        };
        if self.persist_tree(next, cx) {
            if let Some(id) = open {
                if self.favorites.parent_of(id).is_none() {
                    self.ungrouped_closed = false;
                }
                if matches!(action, NameAction::Copy(_) | NameAction::Rename(_)) {
                    let search = self.active_tab().draft.inputs.favorites_search.clone();
                    crate::gui::root::set_input_val(&search, "", window, cx);
                }
                self.run_saved_action(Switch::Open(id, false), window, cx);
            }
        }
    }
}
