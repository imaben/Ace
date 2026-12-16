//! SQL import modal actions.

use crate::gui::root::{new_input, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    default_export_path,
    import_sql_file, tokio_rt,
};
use crate::gui::state::ModalState;
use crate::i18n::{t, t_str, tf, Msg};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn open_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = if let Some(dir) = self.last_export_dir.as_ref().filter(|p| p.is_dir()) {
            dir.join("dump.sql").to_string_lossy().into_owned()
        } else {
            default_export_path("dump", "sql")
        };
        self.modal = Some(ModalState::ImportSql {
            path: new_input(window, cx, "", placeholder, false),
            running: false,
            status: None,
        });
        cx.notify();
    }

    pub(crate) fn browse_import_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path_ent = match &self.modal {
            Some(ModalState::ImportSql { path, .. }) => path.clone(),
            _ => return,
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t(Msg::ImportSqlFile)),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = receiver.await else {
                return;
            };
            let Some(picked) = paths.pop() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if let Some(parent) = picked.parent().filter(|p| p.is_dir()) {
                    this.last_export_dir = Some(parent.to_path_buf());
                }
                set_input_val(&path_ent, picked.to_string_lossy().into_owned(), window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn commit_import_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path_str = match self.modal.as_mut() {
            Some(ModalState::ImportSql {
                path,
                running,
                status,
            }) => {
                if *running {
                    return;
                }
                *running = true;
                *status = Some(t_str(Msg::Importing).to_string());
                read_input_val(path, cx)
            }
            _ => return,
        };
        let Some(conn) = self.active_tab().session.as_ref().map(|s| s.conn.clone()) else {
            return;
        };
        let path_for_dir = path_str.clone();
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { import_sql_file(&conn, &path_str).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Io(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if res.is_ok() {
                    this.remember_export_dir(&path_for_dir);
                }
                if let Some(ModalState::ImportSql {
                    running, status, ..
                }) = this.modal.as_mut()
                {
                    *running = false;
                    match res {
                        Ok((n, ms)) => {
                            *status = Some(tf(
                                Msg::ImportedStatements,
                                &[("count", &n.to_string()), ("ms", &ms.to_string())],
                            ));
                            this.refresh_current_database_objects(window, cx);
                        }
                        Err(e) => {
                            *status = Some(tf(Msg::ImportFailed, &[("error", &e.to_string())]))
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
