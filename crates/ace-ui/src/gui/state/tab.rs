//! Window tab wrapper (connection draft vs workspace).

use gpui_kit::*;
use uuid::Uuid;

use super::draft::ConnectionDraft;
use super::session::WorkspaceSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryDrawerTab {
    #[default]
    History,
    Favorites,
}

/// One window tab — showing the Connection view, a connected Workspace, or a Database Sync workspace.
pub struct WorkspaceTab {
    pub id: Uuid,
    pub draft: ConnectionDraft,
    pub session: Option<WorkspaceSession>,
    pub sync: Option<Box<crate::gui::sync::SyncState>>,
}

impl WorkspaceTab {
    #[cfg(windows)]
    pub(crate) fn can_move_between_windows(&self) -> bool {
        self.sync.is_none()
            && !self.draft.connecting
            && !self.draft.testing
            && self
                .session
                .as_ref()
                .is_none_or(|session| !session.loading.is_any() && session.query_edit.is_none())
    }

    pub fn title(&self, cx: &App) -> String {
        if let Some(sync) = &self.sync {
            sync.tab_title()
        } else if let Some(s) = &self.session {
            let name = if s.info.name.trim().is_empty() {
                s.info.display_host().to_string()
            } else {
                s.info.name.clone()
            };
            if s.current_db.is_empty() {
                name
            } else {
                format!("{name} — {}", s.current_db)
            }
        } else {
            let n = self.draft.inputs.name.read(cx).value().to_string();
            if n.trim().is_empty() {
                crate::i18n::t_str(crate::i18n::Msg::NewConnection).to_string()
            } else {
                n
            }
        }
    }

    pub fn color_index(&self) -> i32 {
        if self.sync.is_some() {
            -1
        } else if let Some(s) = &self.session {
            s.info.color_index
        } else {
            self.draft.color_index
        }
    }
}
