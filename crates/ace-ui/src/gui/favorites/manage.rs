use crate::gui::root::{set_input_val, AceApp};
use crate::gui::state::{ConfirmAction, ModalState, NoticeTone};
use crate::i18n::{t_str, tf, Msg};
use ace_core::{EngineKind, FavoriteNode, FavoritesTree};
use ace_store::save_password;
use ace_store::{delete_password, save_favorites};
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn favorite_error(&mut self, msg: Msg, cx: &mut Context<Self>) {
        self.modal = Some(ModalState::Notice {
            tone: NoticeTone::Error,
            title: t_str(Msg::SavedConnections).into(),
            message: t_str(msg).into(),
        });
        cx.notify();
    }

    pub(crate) fn persist_tree(&mut self, next: FavoritesTree, cx: &mut Context<Self>) -> bool {
        if self.favorites_error {
            self.favorite_error(Msg::FavReadError, cx);
            return false;
        }
        match ace_store::load_favorites() {
            Ok(current) if current.roots == self.favorites.roots => {}
            Ok(_) => {
                self.favorite_error(Msg::FavConflict, cx);
                return false;
            }
            Err(_) => {
                self.favorite_error(Msg::FavReadError, cx);
                return false;
            }
        }
        if save_favorites(&next).is_err() {
            self.favorite_error(Msg::FavoriteSaveFailed, cx);
            return false;
        }
        for weak in crate::gui::query_stash::registered_instances() {
            if weak.entity_id() != cx.entity_id() {
                let _ = weak.update(cx, |app, cx| app.apply_tree(next.clone(), cx));
            }
        }
        self.apply_tree(next, cx);
        true
    }

    fn apply_tree(&mut self, next: FavoritesTree, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            let d = &mut tab.draft;
            d.sidebar_group = d.sidebar_group.filter(|id| next.node(*id).is_some());
            d.selected_group = d.selected_group.filter(|id| next.node(*id).is_some());
            if let Some(id) = d.selected_favorite {
                if let Some(FavoriteNode::Connection { info }) = next.node(id) {
                    if self.favorites.node(id) != next.node(id) {
                        d.stale = true;
                    }
                    let parent = next.parent_of(id);
                    if d.selected_group == d.original_group {
                        d.selected_group = parent;
                    }
                    d.original_group = parent;
                    if let Some(session) = tab.session.as_mut() {
                        session.info.color_index = info.color_index;
                        session.info.name = info.name.clone();
                    }
                } else {
                    d.selected_favorite = None;
                    d.had_database_password = false;
                    d.had_ssh_password = false;
                    d.stale = false;
                    d.new_connection = true;
                }
            }
        }
        if matches!(&self.modal,Some(ModalState::DeleteGroup{id,..}) if next.node(*id).is_none()) {
            self.modal = None;
        }
        self.favorites = next;
        cx.notify();
    }

    pub(crate) fn toggle_favorite_group(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let mut next = self.favorites.clone();
        if let Some(FavoriteNode::Group { expanded, .. }) = next.find_mut(id) {
            *expanded = !*expanded;
            self.persist_tree(next, cx);
        }
    }

    pub(crate) fn expand_favorites(&mut self, open: bool, cx: &mut Context<Self>) {
        let mut next = self.favorites.clone();
        for (id, _) in next.groups() {
            if let Some(FavoriteNode::Group { expanded, .. }) = next.find_mut(id) {
                *expanded = open
            }
        }
        if self.persist_tree(next, cx) {
            self.ungrouped_closed = !open;
        }
    }

    pub(crate) fn move_saved(
        &mut self,
        id: Uuid,
        parent: Option<Uuid>,
        before: Option<Uuid>,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.favorites.clone();
        let changed_group = self.favorites.parent_of(id) != parent;
        if next.move_node(id, parent, before).is_some() && self.persist_tree(next, cx) {
            if !changed_group {
                return;
            }
            if parent.is_none() {
                self.ungrouped_closed = false;
            }
            let d = &mut self.active_tab_mut().draft;
            if d.selected_favorite == Some(id) {
                d.selected_group = parent;
                d.original_group = parent;
                d.sidebar_group = None;
            }
        }
    }

    pub(crate) fn save_connection(
        &mut self,
        as_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut info = self.build_form_info(cx);
        let d = &self.active_tab().draft;
        let parent = d.selected_group;
        let existing = if as_name.is_some() {
            None
        } else {
            d.selected_favorite
        };
        if existing.is_some() && d.stale {
            self.favorite_error(Msg::FavStale, cx);
            return false;
        }
        let clear_db = existing.is_some() && d.had_database_password;
        let clear_ssh = existing.is_some() && d.had_ssh_password;
        if let Some(id) = existing {
            if d.original_group != parent && d.fields_unchanged(cx) {
                if self.favorites.node(id).is_none() {
                    self.favorite_error(Msg::FavMissing, cx);
                    return false;
                }
                self.move_saved(id, parent, None, cx);
                if self.modal.is_some() || self.favorites.parent_of(id) != parent {
                    return false;
                }
                self.active_tab_mut().draft.test_status =
                    Some((true, t_str(Msg::FavoriteSaved).to_owned()));
                return true;
            }
        }
        if let Some(name) = as_name {
            info.name = name;
        }
        if info.name.trim().is_empty() {
            info.name = if info.engine == EngineKind::Sqlite {
                "SQLite DB".into()
            } else {
                format!("{}@{}", info.user, info.display_host())
            };
        }
        let id = existing.unwrap_or_else(Uuid::new_v4);
        info.id = id;
        info.keychain_id = Some(id.to_string());
        let mut next = self.favorites.clone();
        if let Some(FavoriteNode::Connection { info: previous }) = next.node(id) {
            if previous.engine == info.engine {
                info.search_path = previous.search_path.clone();
                info.color = previous.color.clone();
            }
        }
        let stored = info.without_secrets();
        let ok = if existing.is_some() {
            if let Some(FavoriteNode::Connection { info: old }) = next.find_mut(id) {
                *old = stored;
                next.parent_of(id) == parent || next.move_node(id, parent, None).is_some()
            } else {
                false
            }
        } else {
            next.insert_into(parent, FavoriteNode::connection(stored))
                .is_some()
        };
        if !ok {
            self.favorite_error(Msg::FavMissing, cx);
            return false;
        }
        next.expand_path(parent);
        if !self.persist_tree(next, cx) {
            return false;
        }
        if parent.is_none() {
            self.ungrouped_closed = false;
        }
        let db = info.password.as_deref().filter(|s| !s.is_empty());
        let ssh = info
            .ssh
            .as_ref()
            .and_then(|s| s.password.as_deref())
            .filter(|s| !s.is_empty());
        let sync_password = |key: &str, value: Option<&str>, clear: bool| match value {
            Some(value) => save_password(key, value).is_ok(),
            None if clear => delete_password(key).is_ok(),
            None => true,
        };
        let db_ok = sync_password(&id.to_string(), db, clear_db);
        let ssh_ok = sync_password(&format!("{id}:ssh"), ssh, clear_ssh);
        let saved = db_ok && ssh_ok;
        let d = &mut self.active_tab_mut().draft;
        set_input_val(&d.inputs.name, info.name, window, cx);
        set_input_val(&d.inputs.favorites_search, "", window, cx);
        d.selected_favorite = Some(id);
        d.sidebar_group = None;
        d.new_connection = false;
        d.stale = false;
        if db_ok {
            d.had_database_password = db.is_some();
        }
        if ssh_ok {
            d.had_ssh_password = ssh.is_some();
        }
        d.test_status = Some((
            saved,
            t_str(if saved {
                Msg::FavoriteSaved
            } else {
                Msg::FavoritePasswordSaveFailed
            })
            .to_owned(),
        ));
        if saved {
            d.mark_clean(cx)
        } else {
            d.baseline = 0;
        }
        cx.notify();
        saved
    }

    pub(crate) fn request_remove_saved(&mut self, id: Uuid, cx: &mut Context<Self>) {
        match self.favorites.node(id) {
            Some(FavoriteNode::Group { .. }) => {
                self.modal = Some(ModalState::DeleteGroup { id, destroy: false })
            }
            Some(n) => {
                self.modal = Some(ModalState::Confirm {
                    title: t_str(Msg::DeleteFavorite).into(),
                    message: tf(Msg::FavRemove, &[("name", n.name())]),
                    confirm_label: t_str(Msg::Delete).into(),
                    sql: None,
                    action: ConfirmAction::DeleteFavorite(id),
                })
            }
            None => return,
        }
        cx.notify();
    }

    pub(crate) fn remove_saved_node(
        &mut self,
        id: Uuid,
        destroy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.favorites.clone();
        let mut removed = vec![];
        if destroy {
            let Some(node) = next.remove(id) else { return };
            let mut nodes = vec![];
            node.walk(&mut nodes);
            for n in nodes {
                if let FavoriteNode::Connection { info } = n {
                    removed.push(info.id)
                }
            }
        } else if next.ungroup(id).is_none() {
            return;
        }
        let active = &self.active_tab().draft;
        let reset = active
            .selected_favorite
            .is_some_and(|id| removed.contains(&id))
            && !active.changed(cx);
        if !self.persist_tree(next, cx) {
            return;
        }
        if reset {
            self.quick_connect_blank(window, cx);
        }
        self.modal = None;
        if !destroy {
            self.ungrouped_closed = false;
        }
        let mut failed = false;
        for key in removed {
            failed |= delete_password(&key.to_string()).is_err();
            failed |= delete_password(&format!("{key}:ssh")).is_err();
        }
        if failed {
            self.favorite_error(Msg::FavoritePasswordDeleteDetails, cx);
        }
        cx.notify();
    }
}
