//! Query draft persistence and window close/quit for `AceApp`.

use crate::gui::root::AceApp;
use crate::gui::state::WorkspaceSession;
use ace_core::ConnectionInfo;
use ace_store::{
    load_connection_draft, query_draft_key, save_connection_draft, ConnectionQueryDraft,
    QueryDraftTab,
};
use gpui_kit::component::input::EditorState;
use gpui_kit::*;
use parking_lot::Mutex;
use std::time::Duration;
use uuid::Uuid;

static INSTANCES: Mutex<Vec<WeakEntity<AceApp>>> = Mutex::new(Vec::new());

pub(crate) fn register_instance(entity: WeakEntity<AceApp>) {
    let mut instances = INSTANCES.lock();
    instances.retain(|weak| weak.upgrade().is_some());
    instances.push(entity);
}

pub(crate) fn registered_instances() -> Vec<WeakEntity<AceApp>> {
    let mut instances = INSTANCES.lock();
    instances.retain(|weak| weak.upgrade().is_some());
    instances.clone()
}

impl AceApp {
    pub(crate) fn query_draft_key_for(&self, tab_id: Uuid, info: &ConnectionInfo) -> String {
        let favorite_id = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.draft.selected_favorite)
            .or_else(|| {
                self.favorites
                    .all_connections()
                    .iter()
                    .any(|c| c.id == info.id)
                    .then_some(info.id)
            });
        query_draft_key(favorite_id, info)
    }

    pub(crate) fn restore_query_draft(
        &self,
        editor: &Entity<EditorState>,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(Some(draft)) = load_connection_draft(key) else {
            return;
        };
        let Some(tab) = draft
            .tabs
            .get(draft.active_tab)
            .or_else(|| draft.tabs.first())
        else {
            return;
        };
        if tab.sql.is_empty() {
            return;
        }
        editor.update(cx, |editor, cx| {
            editor.set_value(tab.sql.clone(), window, cx)
        });
    }

    pub(crate) fn save_session_query_draft(&self, session: &WorkspaceSession, cx: &App) {
        let draft = ConnectionQueryDraft {
            active_tab: 0,
            tabs: vec![QueryDraftTab {
                title: None,
                sql: session.query_editor.read(cx).value().to_string(),
            }],
        };
        if let Err(err) = save_connection_draft(&session.query_draft_key, draft) {
            tracing::warn!("failed to save query draft: {err}");
        }
    }

    pub(crate) fn save_all_query_drafts(&self, cx: &App) {
        for tab in &self.tabs {
            if let Some(session) = tab.session.as_ref() {
                self.save_session_query_draft(session, cx);
            }
        }
    }

    pub(crate) fn schedule_save_query_drafts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft_save_epoch = self.draft_save_epoch.wrapping_add(1);
        let epoch = self.draft_save_epoch;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            this.update(cx, |this, cx| {
                if this.draft_save_epoch == epoch {
                    this.save_all_query_drafts(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Flush drafts and allow the window to close immediately.
    /// Query text is restored the next time the same connection is opened.
    pub(crate) fn on_window_should_close(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.save_all_query_drafts(cx);
        true
    }

    /// Flush drafts and allow the caller to close the window now.
    pub(crate) fn request_close_window(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_all_query_drafts(cx);
        self.allow_close = true;
        true
    }

    pub(crate) fn confirm_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all_query_drafts(cx);
        self.allow_close = true;
        self.modal = None;
        self._modal_subscriptions.clear();
        window.remove_window();
    }

    pub(crate) fn confirm_quit_app(&mut self, cx: &mut Context<Self>) {
        for weak in registered_instances() {
            let _ = weak.update(cx, |app, cx| {
                app.save_all_query_drafts(cx);
                app.allow_close = true;
                app.modal = None;
                app._modal_subscriptions.clear();
            });
        }
        cx.quit();
    }

    pub(crate) fn handle_global_quit(cx: &mut App) {
        for weak in registered_instances() {
            let _ = weak.update(cx, |app, cx| {
                app.save_all_query_drafts(cx);
                app.allow_close = true;
            });
        }
        cx.quit();
    }
}
