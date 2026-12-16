//! Content row delete and reload helpers.

use crate::gui::root::AceApp;
use crate::gui::runtime::{
    exec_single_sql, run_sql_multi, tokio_rt,
};
use crate::gui::state::{
    LoadingScope, ModalState,
    ObjectAction, PendingQueryDelete, RowDeleteTarget,
};
use crate::i18n::{t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_driver::query::CancelToken;
use ace_sql::{
    build_query_result_delete,
    QueryDeleteRequest, QueryUpdateError,
};
use gpui_kit::*;


impl AceApp {
    pub(crate) fn duplicate_selected_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.can_edit_content() {
            return;
        }
        if !s.can_perform_on_selected(ObjectAction::EditData) {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        }
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some((row, _)) = s.selected_cell else {
            self.set_session_status(t_str(Msg::SelectARowToDuplicate), cx);
            return;
        };
        let (_, all) = Self::row_keys(s, row, cx);
        let auto_inc_cols: Vec<String> = s
            .table_meta
            .as_ref()
            .map(|m| {
                m.columns
                    .iter()
                    .filter(|c| c.auto_increment)
                    .map(|c| c.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let entries: Vec<(String, String, bool)> = all
            .into_iter()
            .filter(|(c, _, _)| !auto_inc_cols.contains(c))
            .collect();
        match ace_sql::build_insert_typed(&s.conn.dialect(), s.object_schema(), &table, &entries) {
            Ok(sql) => self.exec_and_reload_content(sql, t_str(Msg::RowDuplicated), window, cx),
            Err(e) => self.set_session_status(e, cx),
        }
    }

    pub(crate) fn on_content_row_click(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = window.modifiers();
        let toggle = modifiers.secondary(cx);
        let range = modifiers.shift;
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.content_table.update(cx, |t, cx| {
                t.delegate_mut().apply_row_click(row, toggle, range);
                t.refresh(cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_content_right_click(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.content_table.update(cx, |t, cx| {
                t.delegate_mut().select_row_if_not_selected(row);
                t.refresh(cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn select_all_content_rows(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if s.main_tab != MainViewTab::Content {
            return;
        }
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.content_table.update(cx, |t, cx| {
                t.delegate_mut().select_all_rows();
                t.refresh(cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn request_delete_content_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() {
            return;
        }
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.can_edit_content() {
            return;
        }
        if s.main_tab != MainViewTab::Content {
            return;
        }
        let mut rows = s.content_table.read(cx).delegate().selected_row_indexes();
        if rows.is_empty() {
            if let Some((row_ix, _)) = s.selected_cell {
                rows.push(row_ix);
            }
        }
        if rows.is_empty() {
            self.set_session_status(t_str(Msg::SelectARowFirst), cx);
            return;
        }
        self.try_prepare_content_delete(
            PendingQueryDelete {
                row_indexes: rows,
                target: RowDeleteTarget::Content,
            },
            window,
            cx,
        );
    }

    pub(crate) fn try_prepare_content_delete(
        &mut self,
        pending: PendingQueryDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.can_perform_on_selected(ObjectAction::EditData) {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        }
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some(result) = s.content_raw.clone() else {
            self.show_query_edit_notice(
                t_str(Msg::CannotDeleteRows),
                t_str(Msg::QueryResultNoLongerAvailable).to_string(),
                cx,
            );
            return;
        };
        let dialect = s.conn.dialect();
        let current_db = s.object_schema().to_string();
        let object_is_view = Self::object_is_view(s, &current_db, &table);
        let meta = Self::query_edit_table_meta(s, &current_db, &table).cloned();
        let source_sql = {
            let db = if current_db.is_empty() {
                None
            } else {
                Some(current_db.as_str())
            };
            format!("SELECT * FROM {}", dialect.qualified_name(db, &table))
        };

        let request = QueryDeleteRequest {
            dialect: &dialect,
            current_database: &current_db,
            source_sql: Some(source_sql.as_str()),
            result: &result,
            row_indexes: &pending.row_indexes,
            table_meta: meta.as_ref(),
            object_is_view,
        };

        match build_query_result_delete(request) {
            Ok(plan) => {
                self.modal = Some(ModalState::ConfirmQueryDelete {
                    sql: plan.sql,
                    row_indexes: plan.row_indexes,
                    target: RowDeleteTarget::Content,
                });
                cx.notify();
            }
            Err(QueryUpdateError::NeedTableMeta { database, table }) => {
                let db = if database.is_empty() {
                    current_db.clone()
                } else {
                    database
                };
                self.fetch_meta_then_prepare_delete(tab_id, db, table, pending, window, cx);
            }
            Err(err) => {
                self.show_query_edit_notice(t_str(Msg::CannotDeleteRows), err.to_string(), cx);
            }
        }
    }

    pub(crate) fn execute_content_row_delete(
        &mut self,
        sql: String,
        row_indexes: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.supports_gui_mutations() {
            return;
        }
        let conn = s.conn.clone();
        let offset = s.page_offset;
        let sql_clone = sql;
        let row_count = row_indexes.len();
        let cancel = CancelToken::new();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Content, t_str(Msg::DeletingRows));
            s.status = t_str(Msg::DeletingRows).to_string();
            s.active_cancel = Some(cancel.child());
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let delete_res = tokio_rt()
                .spawn(async move { run_sql_multi(&conn, &sql_clone, cancel).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                    s.active_cancel = None;
                }
                match delete_res {
                    Ok(_) => {
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.status = tf(Msg::RowsDeleted, &[("count", &row_count.to_string())]);
                        }
                        this.load_content_page(offset, window, cx);
                    }
                    Err(e) => {
                        this.show_error_notice_for_tab(
                            tab_id,
                            t_str(Msg::CannotDeleteRows),
                            e.user_message(),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn exec_and_reload_content(
        &mut self,
        sql: String,
        ok_msg: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let conn = s.conn.clone();
        let offset = s.page_offset;
        s.loading
            .begin(LoadingScope::Content, t_str(Msg::UpdatingRows));
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { exec_single_sql(&conn, &sql).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                    match res {
                        Ok(_) => {
                            s.status = ok_msg.into();
                            this.load_content_page(offset, window, cx);
                        }
                        Err(e) => s.status = tf(Msg::ErrorWithMsg, &[("error", &e.to_string())]),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
