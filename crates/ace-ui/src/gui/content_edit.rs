//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::{new_input, new_textarea, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{exec_single_sql, fetch_table_page, run_sql_multi, tokio_rt};
use crate::gui::state::{
    LoadingScope, ModalState, PendingQueryDelete, RowDeleteTarget, WorkspaceSession,
};
use crate::i18n::{filter_op_by_label, is_custom_where, t, t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_sql::{
    build_query_result_delete, FilterNode, FilterOp, QueryDeleteRequest, QueryUpdateError,
};
use gpui_kit::component::table::ColumnSort;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn order_clause(session: &WorkspaceSession) -> Option<String> {
        let col = session.sort_column.as_ref()?;
        let dir = if session.sort_desc { "DESC" } else { "ASC" };
        Some(format!("{} {dir}", session.conn.dialect().quote_ident(col)))
    }

    pub(crate) fn load_content_page(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let conn = s.conn.clone();
        let db = s.object_schema().to_string();
        let limit = s.page_size;
        let order = Self::order_clause(s);
        let where_clause = s.where_clause.clone();
        let sort_col = s.sort_column.clone();
        let sort_desc = s.sort_desc;
        let seq = s.table_load_seq;
        s.loading
            .begin(LoadingScope::Content, t_str(Msg::LoadingRows));
        s.selected_cell = None;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    fetch_table_page(
                        &conn,
                        &db,
                        &table,
                        limit,
                        offset,
                        order.as_deref(),
                        where_clause.as_deref(),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                    if s.table_load_seq != seq {
                        cx.notify();
                        return;
                    }
                    s.page_offset = offset;
                    match res {
                        Ok(page) => {
                            let loaded = page.cells.len();
                            s.content_columns = page.columns.clone();
                            s.row_count = page.total_count;
                            s.content_raw = Some(page.raw_result);
                            s.content_table.update(cx, |t, cx| {
                                t.clear_selection(cx);
                                t.delegate_mut().set_data(
                                    page.columns,
                                    page.cells,
                                    sort_col.as_deref(),
                                    sort_desc,
                                );
                                t.refresh(cx);
                            });
                            let start = if loaded == 0 { 0 } else { offset + 1 };
                            let end = offset + loaded;
                            let table_name = s.selected_table.clone().unwrap_or_else(|| "?".into());
                            s.status = tf(
                                Msg::TableRowsRange,
                                &[
                                    ("db", &s.current_db),
                                    ("table", &table_name),
                                    ("start", &start.to_string()),
                                    ("end", &end.to_string()),
                                    ("total", &s.row_count.unwrap_or(0).to_string()),
                                ],
                            );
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

    pub(crate) fn apply_content_sort(
        &mut self,
        col: String,
        sort: ColumnSort,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            match sort {
                ColumnSort::Ascending => {
                    s.sort_column = Some(col);
                    s.sort_desc = false;
                }
                ColumnSort::Descending => {
                    s.sort_column = Some(col);
                    s.sort_desc = true;
                }
                ColumnSort::Default => {
                    s.sort_column = None;
                    s.sort_desc = false;
                }
            }
            s.page_offset = 0;
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn apply_content_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let col_choice = s
            .filter_col_select
            .read(cx)
            .selected_value()
            .map(|v| v.to_string())
            .unwrap_or_else(|| t_str(Msg::CustomWhere).to_string());
        let op_label = s
            .filter_op_select
            .read(cx)
            .selected_value()
            .map(|v| v.to_string())
            .unwrap_or_else(|| "=".into());
        let raw_val = read_input_val(&s.content_filter_value, cx);
        let dialect = s.conn.dialect();

        let where_sql = if is_custom_where(&col_choice) {
            let trimmed = raw_val
                .trim()
                .trim_start_matches("WHERE")
                .trim_start_matches("where")
                .trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            let op = filter_op_by_label(&op_label);
            if op.needs_value() && raw_val.trim().is_empty() {
                None
            } else {
                let node = FilterNode::rule(
                    col_choice,
                    op,
                    if matches!(op, FilterOp::IsNull | FilterOp::IsNotNull) {
                        None
                    } else {
                        Some(raw_val)
                    },
                );
                let clause = node.to_where_clause(&|c| dialect.quote_ident(c));
                if clause.is_empty() {
                    None
                } else {
                    Some(clause)
                }
            }
        };

        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.where_clause = where_sql;
            s.page_offset = 0;
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn clear_content_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inp = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.content_filter_value.clone());
        if let Some(inp) = inp {
            set_input_val(&inp, "", window, cx);
        }
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.where_clause = None;
            s.page_offset = 0;
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn cycle_page_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.page_size = match s.page_size {
                100 => 500,
                500 => 1000,
                _ => 100,
            };
            s.page_offset = 0;
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn on_select_content_cell(
        &mut self,
        row: usize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cell_val = {
            let Some(s) = self.active_tab_mut().session.as_mut() else {
                return;
            };
            s.selected_cell = Some((row, col));
            let val = s
                .content_table
                .read(cx)
                .delegate()
                .cell(row, col)
                .map(|c| {
                    if c.is_null {
                        String::new()
                    } else {
                        c.display.clone()
                    }
                })
                .unwrap_or_default();
            (s.cell_edit_input.clone(), val)
        };
        set_input_val(&cell_val.0, cell_val.1, window, cx);
        cx.notify();
    }

    pub(crate) fn row_keys(
        session: &WorkspaceSession,
        row_ix: usize,
        cx: &App,
    ) -> (Vec<(String, String, bool)>, Vec<(String, String, bool)>) {
        let table = session.content_table.read(cx);
        let Some(row) = table.delegate().row(row_ix) else {
            return (Vec::new(), Vec::new());
        };
        let all: Vec<(String, String, bool)> = session
            .content_columns
            .iter()
            .enumerate()
            .map(|(i, col)| match row.get(i) {
                Some(cell) => (col.clone(), cell.display.clone(), cell.is_null),
                None => (col.clone(), String::new(), true),
            })
            .collect();

        let pks: Vec<(String, String, bool)> = session
            .table_meta
            .as_ref()
            .map(|meta| {
                meta.columns
                    .iter()
                    .filter(|c| c.primary_key)
                    .filter_map(|c| {
                        let idx = session.content_columns.iter().position(|n| n == &c.name)?;
                        let cell = row.get(idx)?;
                        Some((c.name.clone(), cell.display.clone(), cell.is_null))
                    })
                    .collect()
            })
            .unwrap_or_default();

        (pks, all)
    }

    pub(crate) fn save_inline_cell_edit(
        &mut self,
        set_null: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some((row, col)) = s.selected_cell else {
            return;
        };
        let new_val = if set_null {
            String::new()
        } else {
            read_input_val(&s.cell_edit_input, cx)
        };
        self.update_cell_value(row, col, new_val, set_null, window, cx);
    }

    pub(crate) fn update_cell_value(
        &mut self,
        row: usize,
        col: usize,
        new_val: String,
        set_null: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some(col_name) = s.content_columns.get(col).cloned() else {
            return;
        };
        let (pks, all) = Self::row_keys(s, row, cx);
        let dialect = s.conn.dialect();
        let db = s.object_schema().to_string();
        let sql = match ace_sql::build_update_row(
            &dialect, &db, &table, &col_name, &new_val, set_null, &pks, &all,
        ) {
            Ok(sql) => sql,
            Err(e) => {
                self.set_session_status(e, cx);
                return;
            }
        };
        let conn = s.conn.clone();
        let offset = s.page_offset;
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Content, t_str(Msg::SavingCell));
        }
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
                            s.status = tf(Msg::UpdatedColumn, &[("column", &col_name)]);
                            this.load_content_page(offset, window, cx);
                        }
                        Err(e) => s.status = tf(Msg::UpdateFailed, &[("error", &e.to_string())]),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_selected_cell_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some((row, col)) = s.selected_cell else {
            return;
        };
        let col_name = s
            .content_columns
            .get(col)
            .cloned()
            .unwrap_or_else(|| format!("col_{col}"));
        let (val, is_null) = s
            .content_table
            .read(cx)
            .delegate()
            .cell(row, col)
            .map(|c| {
                if c.is_null {
                    (String::new(), true)
                } else {
                    (c.display.clone(), false)
                }
            })
            .unwrap_or((String::new(), false));

        self.modal = Some(ModalState::FieldEditor {
            row,
            col,
            column_name: col_name,
            is_null,
            textarea: new_textarea(window, cx, val, t(Msg::FieldValue)),
        });
        cx.notify();
    }

    pub(crate) fn pretty_format_field_editor_json(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ta = match &self.modal {
            Some(ModalState::FieldEditor { textarea, .. }) => textarea.clone(),
            _ => return,
        };
        let raw = ta.read(cx).value().to_string();
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Ok(pretty) = serde_json::to_string_pretty(&parsed) {
                ta.update(cx, |s, cx| s.set_value(pretty, window, cx));
            }
        }
    }

    pub(crate) fn commit_field_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ModalState::FieldEditor {
            row,
            col,
            is_null,
            textarea,
            ..
        }) = self.modal.take()
        {
            let val = textarea.read(cx).value().to_string();
            self.update_cell_value(row, col, val, is_null, window, cx);
        }
    }

    pub(crate) fn copy_selected_cell(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some((row, col)) = s.selected_cell else {
            return;
        };
        if let Some(cell) = s.content_table.read(cx).delegate().cell(row, col) {
            cx.write_to_clipboard(ClipboardItem::new_string(cell.display.clone()));
            self.set_session_status(t_str(Msg::CopiedCellValue), cx);
        }
    }

    pub(crate) fn copy_selected_row_as_insert(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some((row, _)) = s.selected_cell else {
            self.set_session_status(t_str(Msg::SelectARowFirst), cx);
            return;
        };
        let (_, all) = Self::row_keys(s, row, cx);
        if let Ok(sql) =
            ace_sql::build_insert_typed(&s.conn.dialect(), s.object_schema(), &table, &all)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(format!("{sql};")));
            self.set_session_status(t_str(Msg::CopiedInsertStatement), cx);
        }
    }

    pub(crate) fn open_insert_row_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let cols: Vec<(String, String, bool)> = if let Some(meta) = &s.table_meta {
            meta.columns
                .iter()
                .map(|c| {
                    let placeholder = if c.auto_increment {
                        t_str(Msg::AutoIncrementLeaveNull).to_string()
                    } else if let Some(d) = &c.default {
                        tf(Msg::DefaultValue, &[("value", d)])
                    } else {
                        c.full_type.clone()
                    };
                    let default_null = c.auto_increment || c.nullable;
                    (c.name.clone(), placeholder, default_null)
                })
                .collect()
        } else {
            s.content_columns
                .iter()
                .map(|c| (c.clone(), String::new(), false))
                .collect()
        };
        if cols.is_empty() {
            return;
        }
        let mut columns = Vec::new();
        let mut inputs = Vec::new();
        let mut null_flags = Vec::new();
        for (name, ph, def_null) in cols {
            columns.push(name);
            inputs.push(new_input(window, cx, "", ph, false));
            null_flags.push(def_null);
        }
        self.modal = Some(ModalState::InsertRow {
            table,
            columns,
            inputs,
            null_flags,
        });
        cx.notify();
    }

    pub(crate) fn commit_insert_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::InsertRow {
            table,
            columns,
            inputs,
            null_flags,
        }) = self.modal.take()
        else {
            return;
        };
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let entries: Vec<(String, String, bool)> = columns
            .into_iter()
            .enumerate()
            .map(|(i, col)| {
                let is_null = null_flags.get(i).copied().unwrap_or(false);
                let val = if is_null {
                    String::new()
                } else {
                    read_input_val(&inputs[i], cx)
                };
                (col, val, is_null)
            })
            .collect();

        let sql = match ace_sql::build_insert_typed(
            &s.conn.dialect(),
            s.object_schema(),
            &table,
            &entries,
        ) {
            Ok(sql) => sql,
            Err(e) => {
                self.set_session_status(e, cx);
                return;
            }
        };
        self.exec_and_reload_content(sql, t_str(Msg::RowInserted), window, cx);
    }

    pub(crate) fn duplicate_selected_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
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
        if s.main_tab != MainViewTab::Content {
            return;
        }
        let mut rows = s
            .content_table
            .read(cx)
            .delegate()
            .selected_row_indexes();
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
        let object_is_view = Self::object_is_view(s, &table);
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
        let conn = s.conn.clone();
        let offset = s.page_offset;
        let sql_clone = sql;
        let row_count = row_indexes.len();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Content, t_str(Msg::DeletingRows));
            s.status = t_str(Msg::DeletingRows).to_string();
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let delete_res = tokio_rt()
                .spawn(async move { run_sql_multi(&conn, &sql_clone).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                }
                match delete_res {
                    Ok(_) => {
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.status = tf(Msg::RowsDeleted, &[("count", &row_count.to_string())]);
                        }
                        this.load_content_page(offset, window, cx);
                    }
                    Err(e) => {
                        this.modal = Some(ModalState::Notice {
                            title: t_str(Msg::CannotDeleteRows).to_string(),
                            message: e.to_string(),
                        });
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.status = tf(Msg::ErrorWithMsg, &[("error", &e.to_string())]);
                        }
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

    // ─── DDL Actions (DB / Table / Column / Index / FK / Trigger) ──────────
}
