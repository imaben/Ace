//! Export modal actions.

use crate::gui::root::{new_input, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    default_export_dir, default_export_path, expand_home,
    export_data_with_progress, export_format_ext, export_format_from_ext, export_table, tokio_rt, with_export_extension,
};
use crate::gui::state::{
    EntireTableExport, ExportJob, ExportProgress,
    ModalState,
};
use crate::i18n::{t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_core::AceError;
use ace_driver::result::QueryResult;
use ace_driver::CancelToken;
use ace_io::ExportFormat;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use uuid::Uuid;

impl AceApp {
    pub(crate) fn open_export_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let entire_table = s.selected_table.as_ref().map(|tbl| EntireTableExport {
            database: s.object_schema().to_string(),
            table: tbl.clone(),
            where_clause: s.where_clause.clone(),
            order_by: Self::order_clause(s),
            total_count: if s.content_raw.is_some() && !s.row_count_is_estimate {
                s.row_count
            } else {
                None
            },
        });
        let (source_label, table_name, result) = if s.main_tab == MainViewTab::CustomQuery {
            if let Some(res) = s.query_results.get(s.active_result_idx).cloned() {
                (t_str(Msg::QueryResult).to_string(), None, res)
            } else if let Some(spec) = entire_table.as_ref() {
                (
                    spec.table.clone(),
                    Some(spec.table.clone()),
                    QueryResult::empty(),
                )
            } else {
                self.set_session_status(t_str(Msg::NoQueryResultToExport), cx);
                return;
            }
        } else if let Some(res) = s.content_raw.clone() {
            let tbl = s.selected_table.clone();
            (
                tbl.clone().unwrap_or_else(|| t_str(Msg::Table).to_string()),
                tbl,
                res,
            )
        } else if let Some(spec) = entire_table.as_ref() {
            (
                spec.table.clone(),
                Some(spec.table.clone()),
                QueryResult::empty(),
            )
        } else {
            self.set_session_status(t_str(Msg::SelectTableOrRunQueryFirst), cx);
            return;
        };
        let has_preview = result.is_result_set() || !result.rows.is_empty();
        let export_entire_table = !has_preview && entire_table.is_some();
        let default_name = table_name.as_deref().unwrap_or("export");
        let format = ExportFormat::Sql;
        let ext = export_format_ext(format);
        let default_path = if let Some(dir) = self.last_export_dir.as_ref().filter(|p| p.is_dir()) {
            dir.join(format!(
                "{}.{ext}",
                crate::gui::runtime::sanitize_export_stem(default_name)
            ))
            .to_string_lossy()
            .into_owned()
        } else {
            default_export_path(default_name, ext)
        };
        self.modal = Some(ModalState::Export {
            source_label,
            table_name,
            result,
            path: new_input(window, cx, default_path.clone(), default_path, false),
            format,
            status: None,
            export_entire_table,
            entire_table,
            job: None,
            progress: None,
        });
        cx.notify();
    }

    pub(crate) fn open_export_modal_for_table(
        &mut self,
        table: String,
        format: ExportFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let entire_table = EntireTableExport {
            database: s.object_schema().to_string(),
            table: table.clone(),
            where_clause: None,
            order_by: None,
            total_count: None,
        };
        let ext = export_format_ext(format);
        let default_path = if let Some(dir) = self.last_export_dir.as_ref().filter(|p| p.is_dir()) {
            dir.join(format!(
                "{}.{}",
                crate::gui::runtime::sanitize_export_stem(&table),
                ext
            ))
            .to_string_lossy()
            .into_owned()
        } else {
            default_export_path(&table, ext)
        };
        self.modal = Some(ModalState::Export {
            source_label: table.clone(),
            table_name: Some(table),
            result: QueryResult::empty(),
            path: new_input(window, cx, default_path.clone(), default_path, false),
            format,
            status: None,
            export_entire_table: true,
            entire_table: Some(entire_table),
            job: None,
            progress: None,
        });
        cx.notify();
    }

    pub(crate) fn set_export_entire_table(&mut self, checked: bool, cx: &mut Context<Self>) {
        if let Some(ModalState::Export {
            export_entire_table,
            entire_table,
            ..
        }) = self.modal.as_mut()
        {
            if entire_table.is_none() {
                return;
            }
            *export_entire_table = checked;
        }
        cx.notify();
    }

    pub(crate) fn set_export_format(
        &mut self,
        fmt: ExportFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path_ent = match self.modal.as_mut() {
            Some(ModalState::Export { format, path, .. }) => {
                *format = fmt;
                path.clone()
            }
            _ => return,
        };
        let cur = read_input_val(&path_ent, cx);
        let updated = with_export_extension(&cur, fmt);
        set_input_val(&path_ent, updated, window, cx);
        cx.notify();
    }

    pub(crate) fn browse_export_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (path_ent, format) = match &self.modal {
            Some(ModalState::Export { path, format, .. }) => (path.clone(), *format),
            _ => return,
        };
        let current = expand_home(&read_input_val(&path_ent, cx));
        let current_path = PathBuf::from(&current);
        let file_name = current_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("export.{}", export_format_ext(format)));
        let dir = current_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
            .map(|p| p.to_path_buf())
            .or_else(|| self.last_export_dir.clone().filter(|p| p.is_dir()))
            .unwrap_or_else(default_export_dir);

        let receiver = cx.prompt_for_new_path(&dir, Some(&file_name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(picked))) = receiver.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if let Some(parent) = picked.parent().filter(|p| p.is_dir()) {
                    this.last_export_dir = Some(parent.to_path_buf());
                }
                if let Some(new_fmt) = export_format_from_ext(picked.extension()) {
                    if let Some(ModalState::Export { format, .. }) = this.modal.as_mut() {
                        *format = new_fmt;
                    }
                }
                set_input_val(&path_ent, picked.to_string_lossy().into_owned(), window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn remember_export_dir(&mut self, path: &str) {
        let expanded = expand_home(path);
        if let Some(parent) = Path::new(&expanded).parent().filter(|p| p.is_dir()) {
            self.last_export_dir = Some(parent.to_path_buf());
        }
    }

    pub(crate) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(ModalState::Export { job: Some(job), .. }) = self.modal.as_ref() {
            job.cancel.cancel();
            cx.notify();
        }
    }

    pub(crate) fn commit_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.active_tab().session.as_ref().map(|s| s.conn.clone()) else {
            return;
        };
        let Some(ModalState::Export {
            path,
            result,
            table_name,
            format,
            export_entire_table,
            entire_table,
            job,
            status,
            progress,
            ..
        }) = self.modal.as_mut()
        else {
            return;
        };
        if job.is_some() {
            return;
        }

        let entire = if *export_entire_table {
            let Some(spec) = entire_table.clone() else {
                *status = Some(t_str(Msg::SelectTableOrRunQueryFirst).to_string());
                cx.notify();
                return;
            };
            Some((conn.clone(), spec))
        } else {
            if !result.is_result_set() && result.rows.is_empty() {
                *status = Some(t_str(Msg::NoQueryResultToExport).to_string());
                cx.notify();
                return;
            }
            None
        };

        let path = read_input_val(path, cx);
        let format = *format;
        let rows = entire
            .is_none()
            .then(|| (result.clone(), table_name.clone(), conn.dialect()));
        let initial_progress = ExportProgress {
            done: 0,
            total: match &entire {
                Some((_, spec)) => spec.total_count,
                None => Some(result.rows.len() as u64),
            },
        };
        let id = Uuid::new_v4();
        let cancel = CancelToken::new();
        *job = Some(ExportJob {
            id,
            cancel: cancel.clone(),
        });
        *status = None;
        *progress = Some(initial_progress);
        let path_for_status = path.clone();
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let (tx, mut rx) = tokio::sync::watch::channel(initial_progress);
            let work = tokio_rt().spawn(async move {
                let on_progress = move |done, total| {
                    tx.send_replace(ExportProgress { done, total });
                };
                if let Some((conn, spec)) = entire {
                    export_table(&conn, &path, spec, format, cancel, on_progress).await
                } else if let Some((result, table, dialect)) = rows {
                    export_data_with_progress(
                        &path,
                        result,
                        table,
                        dialect,
                        format,
                        cancel,
                        on_progress,
                    )
                    .await
                } else {
                    unreachable!("export source was validated")
                }
            });

            while rx.changed().await.is_ok() {
                let latest = *rx.borrow_and_update();
                this.update_in(cx, |this, _window, cx| {
                    if let Some(ModalState::Export {
                        progress,
                        job: Some(job),
                        ..
                    }) = this.modal.as_mut()
                    {
                        if job.id == id {
                            *progress = Some(latest);
                            cx.notify();
                        }
                    }
                })
                .ok();
            }

            let result = work
                .await
                .unwrap_or_else(|error| Err(AceError::Io(error.to_string())));
            this.update_in(cx, |this, _window, cx| {
                let Some(ModalState::Export {
                    job,
                    status,
                    progress,
                    ..
                }) = this.modal.as_mut()
                else {
                    return;
                };
                if !job.as_ref().is_some_and(|job| job.id == id) {
                    return;
                }
                *job = None;
                *progress = None;
                *status = Some(match &result {
                    Ok(count) => tf(
                        Msg::ExportedRowsSuccessfully,
                        &[("count", &count.to_string())],
                    ),
                    Err(AceError::Cancelled) => t_str(Msg::ExportCancelled).to_owned(),
                    Err(error) => tf(Msg::ExportFailed, &[("error", &error.to_string())]),
                });
                if result.is_ok() {
                    this.remember_export_dir(&path_for_status);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
