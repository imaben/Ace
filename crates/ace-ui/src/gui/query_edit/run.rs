//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::{new_input, read_input_val, AceApp};
use crate::gui::runtime::{
    query_result_to_cells, resolve_query_result_origin, run_sql_multi, tokio_rt,
};
use crate::gui::state::{LoadingScope, ModalState};
use crate::i18n::{t, t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_core::AceError;
use ace_driver::query::CancelToken;
use ace_store::HistoryStore;
use gpui_kit::*;
use super::helpers::explain_statement;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn run_custom_query(
        &mut self,
        current_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let editor = s.query_editor.read(cx);
        let full_sql = editor.value().to_string();
        let selected = editor.selected_text().to_string();
        let cursor_offset = editor.cursor();
        let sql_to_run = if current_only {
            if !selected.trim().is_empty() {
                selected
            } else {
                ace_sql::statement_at_cursor(&full_sql, cursor_offset)
                    .unwrap_or_else(|| full_sql.clone())
            }
        } else {
            full_sql
        };

        self.run_editor_sql(sql_to_run, false, window, cx);
    }

    fn run_editor_sql(
        &mut self,
        sql_to_run: String,
        explain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if s.loading.query() {
            return;
        }
        if sql_to_run.trim().is_empty() {
            return;
        }
        self.execute_query_sql(tab_id, sql_to_run, explain, window, cx);
    }

    /// Execute the given SQL in query tab and show its results.
    fn execute_query_sql(
        &mut self,
        tab_id: Uuid,
        sql_to_run: String,
        explain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        let conn = s.conn.clone();
        let raw_conn = s.raw_conn.clone();
        let engine = s.info.engine;
        let query_schema = s.query_schema.clone();
        let session_id = s.info.id.to_string();
        let sql_history = sql_to_run.clone();
        let cancel = CancelToken::new();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Query, t_str(Msg::RunningQuery));
            s.query_cancel = Some(cancel.clone());
            s.main_tab = MainViewTab::CustomQuery;
            s.query_error = None;
            s.query_message = t_str(Msg::Running).to_string();
            s.active_cancel = Some(cancel.child());
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    let out = if explain {
                        crate::gui::runtime::run_explain(&conn, &sql_to_run, cancel).await?
                    } else {
                        run_sql_multi(&conn, &sql_to_run, cancel).await?
                    };
                    let mut non_empty_sets = Vec::new();
                    let mut source_sqls = Vec::new();
                    let mut origins = Vec::new();
                    for (i, result) in out.results.into_iter().enumerate() {
                        if result.columns.is_empty() {
                            continue;
                        }
                        let sql = out
                            .statements
                            .get(i)
                            .cloned()
                            .unwrap_or_else(|| sql_to_run.clone());
                        let origin = resolve_query_result_origin(
                            &raw_conn,
                            engine,
                            &query_schema,
                            sql.clone(),
                            &result,
                        )
                        .await;
                        source_sqls.push(sql);
                        origins.push(origin);
                        non_empty_sets.push(result);
                    }
                    let current_db = conn.current_database().await.ok().flatten();
                    Ok::<_, AceError>((
                        out.total_duration_ms,
                        out.total_affected,
                        out.statement_count,
                        non_empty_sets,
                        source_sqls,
                        origins,
                        current_db,
                    ))
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.query_cancel = None;
                    s.loading.end(LoadingScope::Query);
                    s.active_cancel = None;
                    match res {
                        Ok((
                            ms,
                            affected,
                            count,
                            non_empty_sets,
                            source_sqls,
                            origins,
                            current_db,
                        )) => {
                            s.query_error = None;
                            s.active_result_idx = 0;
                            s.query_source_sqls = source_sqls;
                            s.query_result_origins = origins;
                            s.query_edit = None;
                            s.query_edit_meta = None;
                            s.query_edit_ignore_blur = true;
                            if let Some(first) = non_empty_sets.first() {
                                let (cols, cells) = query_result_to_cells(first);
                                let rows_n = cells.len();
                                s.query_result_table.update(cx, |t, cx| {
                                    t.clear_selection(cx);
                                    t.delegate_mut().clear_editing();
                                    t.delegate_mut().set_data(cols, cells, None, false);
                                    t.refresh(cx);
                                });
                                s.query_message = if non_empty_sets.len() > 1 {
                                    tf(
                                        Msg::ResultSetsRowsTime,
                                        &[
                                            ("count", &non_empty_sets.len().to_string()),
                                            ("rows", &rows_n.to_string()),
                                            ("ms", &ms.to_string()),
                                        ],
                                    )
                                } else {
                                    tf(
                                        Msg::RowsTime,
                                        &[("rows", &rows_n.to_string()), ("ms", &ms.to_string())],
                                    )
                                };
                            } else {
                                s.query_result_table.update(cx, |t, cx| {
                                    t.delegate_mut().clear();
                                    t.refresh(cx);
                                });
                                s.query_message = tf(
                                    Msg::OkStatementsAffected,
                                    &[
                                        ("count", &count.to_string()),
                                        ("affected", &affected.to_string()),
                                        ("ms", &ms.to_string()),
                                    ],
                                );
                            }
                            s.query_results = non_empty_sets;
                            if let Some(db) = current_db.filter(|name| !name.is_empty()) {
                                if s.current_db != db && !s.info.engine.is_postgres_family() {
                                    s.current_db = db.clone();
                                    if !s.uses_schema_browser() {
                                        s.current_schema = db.clone();
                                    }
                                    s.query_schema = db;
                                }
                            }
                            this.prefetch_query_edit_meta(tab_id, window, cx);
                            match ace_sql::catalog_refresh_for_sql(&sql_history) {
                                ace_sql::CatalogRefresh::Databases => {
                                    this.refresh_databases_and_tables(window, cx);
                                }
                                ace_sql::CatalogRefresh::Objects => {
                                    this.refresh_database_objects_in(tab_id, window, cx);
                                }
                                ace_sql::CatalogRefresh::None => {}
                            }

                            if let Ok(store) = HistoryStore::open() {
                                let _ = store.add_history(
                                    Some(&session_id),
                                    &sql_history,
                                    true,
                                    ms,
                                    None,
                                );
                                this.query_history = store.recent(50).unwrap_or_default();
                            }
                        }
                        Err(AceError::Cancelled) => {
                            s.query_error = None;
                            s.query_message = t_str(Msg::QueryCancelled).to_string();
                            s.status = t_str(Msg::QueryCancelled).to_string();
                        }
                        Err(e) => {
                            let err_s = e.to_string();
                            s.query_error = Some(err_s.clone());
                            s.query_message = t_str(Msg::QueryFailed).to_string();
                            s.query_results.clear();
                            s.query_source_sqls.clear();
                            s.query_result_origins.clear();
                            s.query_edit = None;
                            s.query_edit_meta = None;
                            if let Ok(store) = HistoryStore::open() {
                                let _ = store.add_history(
                                    Some(&session_id),
                                    &sql_history,
                                    false,
                                    0,
                                    Some(&err_s),
                                );
                                this.query_history = store.recent(50).unwrap_or_default();
                            }
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub(crate) fn cancel_editor_query(&mut self, cx: &mut Context<Self>) {
        if let Some(token) = self
            .active_tab()
            .session
            .as_ref()
            .and_then(|session| session.query_cancel.as_ref())
        {
            token.cancel();
            cx.notify();
        }
    }
    pub(crate) fn select_query_result_set(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        if let Some(res) = s.query_results.get(idx) {
            s.active_result_idx = idx;
            s.query_edit = None;
            s.query_edit_ignore_blur = true;
            let (cols, cells) = query_result_to_cells(res);
            s.query_result_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear_editing();
                t.delegate_mut().set_data(cols, cells, None, false);
                t.refresh(cx);
            });
        }
        self.prefetch_query_edit_meta(tab_id, window, cx);
        cx.notify();
    }
    pub(crate) fn format_query_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.query_editor.clone())
        else {
            return;
        };
        let raw = editor.read(cx).value().to_string();
        let formatted = ace_sql::format_sql(&raw);
        editor.update(cx, |e, cx| e.set_value(formatted, window, cx));
    }

    /// Run EXPLAIN for the current statement without modifying the editor.
    ///
    /// Uses the same rule as "run current": if text is selected, that selection is
    /// explained; otherwise the statement at the caret is explained. Other
    /// statements in the editor are not executed.
    pub(crate) fn explain_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_tab().session.as_ref() else {
            return;
        };
        if !session.conn.capabilities().explain || session.loading.query() {
            return;
        }
        let editor = session.query_editor.read(cx);
        let sql = explain_statement(
            editor.value().as_ref(),
            &editor.selected_text().to_string(),
            editor.cursor(),
        );
        match sql {
            Some(sql) => self.run_editor_sql(sql, true, window, cx),
            None => {
                if let Some(session) = self.active_tab_mut().session.as_mut() {
                    session.query_message = t_str(Msg::ExplainSelectStatement).to_owned();
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn load_sql_into_editor(
        &mut self,
        sql: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.query_editor.clone())
        {
            editor.update(cx, |e, cx| e.set_value(sql, window, cx));
        }
    }

    pub(crate) fn open_save_query_favorite_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let sql = s.query_editor.read(cx).value().to_string();
        if sql.trim().is_empty() {
            return;
        }
        self.modal = Some(ModalState::SaveQueryFavorite {
            name: new_input(window, cx, "", t(Msg::FavoriteQueryName), false),
            sql,
        });
        cx.notify();
    }

    pub(crate) fn commit_save_query_favorite(&mut self, cx: &mut Context<Self>) {
        let Some(ModalState::SaveQueryFavorite { name, sql }) = self.modal.take() else {
            return;
        };
        let n = read_input_val(&name, cx).trim().to_string();
        if n.is_empty() {
            return;
        }
        if let Ok(store) = HistoryStore::open() {
            let _ = store.add_favorite(&n, &sql);
            self.query_favorites = store.list_favorites().unwrap_or_default();
        }
        cx.notify();
    }

    pub(crate) fn delete_query_favorite(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if let Ok(store) = HistoryStore::open() {
            let _ = store.delete_favorite(id);
            self.query_favorites = store.list_favorites().unwrap_or_default();
        }
        cx.notify();
    }

    pub(crate) fn delete_query_history_entry(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Ok(store) = HistoryStore::open() {
            let _ = store.delete_history(id);
            self.query_history = store.recent(50).unwrap_or_default();
        }
        cx.notify();
    }

    pub(crate) fn clear_query_history(&mut self, cx: &mut Context<Self>) {
        if let Ok(store) = HistoryStore::open() {
            let _ = store.clear_history();
            self.query_history.clear();
        }
        cx.notify();
    }

    pub(crate) fn clear_query_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.query_editor.clone())
        {
            editor.update(cx, |e, cx| e.set_value("", window, cx));
        }
    }

    pub(crate) fn on_query_result_row_click(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = window.modifiers();
        let toggle = modifiers.secondary(cx);
        let range = modifiers.shift;
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut().apply_row_click(row, toggle, range);
                t.refresh(cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn on_query_result_right_click(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut().select_row_if_not_selected(row);
                t.refresh(cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn select_all_query_result_rows(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if s.main_tab != MainViewTab::CustomQuery {
            return;
        }
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut().select_all_rows();
                t.refresh(cx);
            });
        }
        cx.notify();
    }
}
