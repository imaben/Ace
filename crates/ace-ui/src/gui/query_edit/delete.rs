//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::AceApp;
use crate::gui::runtime::{query_result_to_cells, run_sql_multi, tokio_rt};
use crate::gui::state::{
    LoadingScope, ModalState, PendingQueryDelete, RowDeleteTarget,
};
use crate::i18n::{t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_driver::query::CancelToken;
use ace_sql::{build_query_result_delete, QueryDeleteRequest, QueryUpdateError};
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn request_delete_query_result_rows(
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
        if !s.supports_gui_mutations() {
            return;
        }
        if s.main_tab != MainViewTab::CustomQuery {
            return;
        }
        let rows = s
            .query_result_table
            .read(cx)
            .delegate()
            .selected_row_indexes();
        if rows.is_empty() {
            return;
        }
        self.try_prepare_query_delete(
            PendingQueryDelete {
                row_indexes: rows,
                target: RowDeleteTarget::QueryResult,
            },
            window,
            cx,
        );
    }

    pub(crate) fn try_prepare_query_delete(
        &mut self,
        pending: PendingQueryDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(result) = s.query_results.get(s.active_result_idx).cloned() else {
            self.show_query_edit_notice(
                t_str(Msg::CannotDeleteRows),
                t_str(Msg::QueryResultNoLongerAvailable).to_string(),
                cx,
            );
            return;
        };
        let source_sql = Self::current_query_source_sql(s);
        let dialect = s.conn.dialect();
        let parsed_ref = source_sql
            .as_deref()
            .and_then(|sql| ace_sql::updatable_select_table(sql).ok());
        let resolved_schema = Self::resolved_query_result_schema(
            s,
            parsed_ref.as_ref().and_then(|t| t.database.as_deref()),
        );
        if s.uses_schema_browser() && resolved_schema.is_none() {
            if let Some(tbl) = parsed_ref.as_ref().map(|t| t.table.as_str()) {
                self.show_query_edit_notice(
                    t_str(Msg::CannotDeleteRows),
                    tf(Msg::QuerySourceSchemaUnknown, &[("table", tbl)]),
                    cx,
                );
                return;
            }
        }
        let current_db = resolved_schema.unwrap_or_default();
        let table_guess = parsed_ref.map(|t| {
            (
                t.database
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| current_db.clone()),
                t.table,
            )
        });
        let origin_is_view = Self::current_query_origin(s).and_then(|o| o.resolved_is_view);
        let object_is_view = origin_is_view.unwrap_or_else(|| {
            table_guess
                .as_ref()
                .map(|(db, table)| Self::object_is_view(s, db, table))
                .unwrap_or(false)
        });
        let meta = table_guess
            .as_ref()
            .and_then(|(db, table)| Self::query_edit_table_meta(s, db, table).cloned());

        let request = QueryDeleteRequest {
            dialect: &dialect,
            current_database: &current_db,
            source_sql: source_sql.as_deref(),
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
                    target: pending.target,
                });
                cx.notify();
            }
            Err(QueryUpdateError::NeedTableMeta { database, table }) => {
                let db = if database.is_empty() {
                    current_db.clone()
                } else {
                    database
                };
                if db.is_empty() && s.uses_schema_browser() {
                    self.show_query_edit_notice(
                        t_str(Msg::CannotDeleteRows),
                        tf(Msg::QuerySourceSchemaUnknown, &[("table", &table)]),
                        cx,
                    );
                    return;
                }
                self.fetch_meta_then_prepare_delete(tab_id, db, table, pending, window, cx);
            }
            Err(err) => {
                self.show_query_edit_notice(t_str(Msg::CannotDeleteRows), err.to_string(), cx);
            }
        }
    }

    pub(crate) fn fetch_meta_then_prepare_delete(
        &mut self,
        tab_id: Uuid,
        database: String,
        table: String,
        pending: PendingQueryDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let conn = s.conn.clone();
        let db = database.clone();
        let tbl = table.clone();
        let loading_scope = match pending.target {
            RowDeleteTarget::QueryResult => LoadingScope::Query,
            RowDeleteTarget::Content => LoadingScope::Content,
        };
        self.set_session_status(tf(Msg::LoadingStructureForTable, &[("table", &table)]), cx);
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(loading_scope, tf(Msg::LoadingTable, &[("table", &table)]));
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { conn.table_meta(&db, &tbl).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(loading_scope);
                    match res {
                        Ok(meta) => {
                            s.query_edit_meta = Some(meta.clone());
                            if pending.target == RowDeleteTarget::Content {
                                s.table_meta = Some(meta);
                            }
                            match pending.target {
                                RowDeleteTarget::QueryResult => {
                                    this.try_prepare_query_delete(pending, window, cx);
                                }
                                RowDeleteTarget::Content => {
                                    this.try_prepare_content_delete(pending, window, cx);
                                }
                            }
                        }
                        Err(e) => {
                            this.show_query_edit_notice(
                                t_str(Msg::CannotDeleteRows),
                                tf(
                                    Msg::FailedToLoadTableMetadata,
                                    &[("table", &table), ("error", &e.to_string())],
                                ),
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn execute_query_result_delete(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = match &self.modal {
            Some(ModalState::ConfirmQueryDelete { target, .. }) => *target,
            _ => return,
        };
        if target == RowDeleteTarget::Content {
            let Some(ModalState::ConfirmQueryDelete {
                sql, row_indexes, ..
            }) = self.modal.take()
            else {
                return;
            };
            self.execute_content_row_delete(sql, row_indexes, window, cx);
            return;
        }
        let Some(ModalState::ConfirmQueryDelete {
            sql, row_indexes, ..
        }) = self.modal.take()
        else {
            return;
        };
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.supports_gui_mutations() {
            return;
        }
        let result_idx = s.active_result_idx;
        let source_sql = Self::current_query_source_sql(s);
        let conn = s.conn.clone();
        let refresh_conn = s.conn.clone();
        let sql_clone = sql.clone();
        let row_count = row_indexes.len();
        let cancel = CancelToken::new();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Query, t_str(Msg::DeletingRows));
            s.status = t_str(Msg::DeletingRows).to_string();
            s.active_cancel = Some(cancel.child());
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let delete_res = tokio_rt()
                .spawn(async move { run_sql_multi(&conn, &sql_clone, cancel.child()).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            let refresh_res = match (&delete_res, source_sql.clone()) {
                (Ok(_), Some(source)) => Some(
                    tokio_rt()
                        .spawn(async move {
                            run_sql_multi(&refresh_conn, &source, CancelToken::new()).await
                        })
                        .await
                        .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string()))),
                ),
                _ => None,
            };

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Query);
                    s.active_cancel = None;
                    match delete_res {
                        Ok(_) => {
                            s.status = tf(Msg::RowsDeleted, &[("count", &row_count.to_string())]);
                            match refresh_res {
                                Some(Ok(out)) => {
                                    if let Some(first) =
                                        out.results.into_iter().find(|r| !r.columns.is_empty())
                                    {
                                        if let Some(slot) = s.query_results.get_mut(result_idx) {
                                            *slot = first.clone();
                                        }
                                        if let Some(slot) = s.query_source_sqls.get_mut(result_idx)
                                        {
                                            if let Some(src) = source_sql {
                                                *slot = src;
                                            }
                                        }
                                        let (cols, cells) = query_result_to_cells(&first);
                                        s.query_edit = None;
                                        s.query_edit_ignore_blur = true;
                                        s.query_result_table.update(cx, |t, cx| {
                                            t.clear_selection(cx);
                                            t.delegate_mut().clear_editing();
                                            t.delegate_mut().set_data(cols, cells, None, false);
                                            t.refresh(cx);
                                        });
                                    } else if let Some(existing) =
                                        s.query_results.get_mut(result_idx)
                                    {
                                        existing.rows.clear();
                                        s.query_edit = None;
                                        s.query_edit_ignore_blur = true;
                                        s.query_result_table.update(cx, |t, cx| {
                                            t.clear_selection(cx);
                                            t.delegate_mut().clear();
                                            t.refresh(cx);
                                        });
                                    }
                                    this.prefetch_query_edit_meta(tab_id, window, cx);
                                }
                                Some(Err(e)) => {
                                    this.show_error_notice_for_tab(
                                        tab_id,
                                        t_str(Msg::CannotDeleteRows),
                                        tf(
                                            Msg::DeleteRefreshFailed,
                                            &[("error", e.user_message())],
                                        ),
                                        cx,
                                    );
                                }
                                None => {
                                    if let Some(existing) = s.query_results.get_mut(result_idx) {
                                        let mut removed = row_indexes.clone();
                                        removed.sort_unstable();
                                        removed.dedup();
                                        for ix in removed.into_iter().rev() {
                                            if ix < existing.rows.len() {
                                                existing.rows.remove(ix);
                                            }
                                        }
                                        let (cols, cells) = query_result_to_cells(existing);
                                        s.query_edit = None;
                                        s.query_edit_ignore_blur = true;
                                        s.query_result_table.update(cx, |t, cx| {
                                            t.clear_selection(cx);
                                            t.delegate_mut().clear_editing();
                                            t.delegate_mut().set_data(cols, cells, None, false);
                                            t.refresh(cx);
                                        });
                                    }
                                }
                            }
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
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
