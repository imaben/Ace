//! Query draft persistence and window-close confirmation for `AceApp`.

use crate::gui::root::AceApp;
use crate::gui::state::{ConfirmAction, ModalState, WorkspaceSession};
use crate::i18n::{t_str, Msg};
use ace_core::ConnectionInfo;
use ace_store::{
    load_connection_draft, queries_need_close_prompt, query_draft_key, save_connection_draft,
    ConnectionQueryDraft, QueryDraftTab,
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

fn registered_instances() -> Vec<WeakEntity<AceApp>> {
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

    pub(crate) fn window_query_sqls(&self, cx: &App) -> Vec<String> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.session.as_ref())
            .map(|session| session.query_editor.read(cx).value().to_string())
            .collect()
    }

    pub(crate) fn window_has_written_queries(&self, cx: &App) -> bool {
        queries_need_close_prompt(self.window_query_sqls(cx).iter().map(String::as_str))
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

    pub(crate) fn prompt_close_or_quit(&mut self, quit: bool, cx: &mut Context<Self>) {
        self.modal = Some(if quit {
            ModalState::Confirm {
                title: t_str(Msg::QuitWithQueriesTitle).to_string(),
                message: t_str(Msg::QuitWithQueriesMessage).to_string(),
                confirm_label: t_str(Msg::QuitWithQueriesConfirm).to_string(),
                sql: None,
                action: ConfirmAction::QuitApp,
            }
        } else {
            ModalState::Confirm {
                title: t_str(Msg::CloseWindowTitle).to_string(),
                message: t_str(Msg::CloseWindowMessage).to_string(),
                confirm_label: t_str(Msg::CloseWindowConfirm).to_string(),
                sql: None,
                action: ConfirmAction::CloseWindow,
            }
        });
        cx.notify();
    }

    /// Flush drafts, then allow close or show the close confirmation.
    /// Returns true when the window may close immediately.
    pub(crate) fn on_window_should_close(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.save_all_query_drafts(cx);
        if self.allow_close || !self.window_has_written_queries(cx) {
            true
        } else {
            self.prompt_close_or_quit(false, cx);
            false
        }
    }

    /// Flush drafts, then allow close or show the close confirmation.
    /// Returns true when the caller should close the window now.
    pub(crate) fn request_close_window(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_all_query_drafts(cx);
        if self.allow_close || !self.window_has_written_queries(cx) {
            self.allow_close = true;
            true
        } else {
            self.prompt_close_or_quit(false, cx);
            false
        }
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
        let instances = registered_instances();
        let active_id = cx.active_window().map(|handle| handle.window_id());
        let mut needs_prompt = false;
        let mut prompt_on: Option<WeakEntity<AceApp>> = None;

        for weak in &instances {
            let is_active = weak
                .update(cx, |app, cx| {
                    app.save_all_query_drafts(cx);
                    let has_queries = app.window_has_written_queries(cx);
                    let is_active = active_id
                        .map(|id| app.window_handle.window_id() == id)
                        .unwrap_or(false);
                    (has_queries, is_active)
                })
                .ok();
            if let Some((has_queries, is_active)) = is_active {
                if has_queries {
                    needs_prompt = true;
                    if is_active || prompt_on.is_none() {
                        prompt_on = Some(weak.clone());
                    }
                }
            }
        }

        if !needs_prompt {
            cx.quit();
            return;
        }
        if let Some(weak) = prompt_on {
            let _ = weak.update(cx, |app, cx| app.prompt_close_or_quit(true, cx));
        } else {
            cx.quit();
        }
    }
}
