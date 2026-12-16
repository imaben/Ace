//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::data_grid::GridCell;
use crate::gui::root::{read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{exec_single_sql, tokio_rt};
use crate::gui::state::{
    LoadingScope, ModalState, NoticeTone, PendingQueryUpdate, QueryCellEdit,
};
use crate::i18n::{t_str, tf, Msg};
use ace_sql::{
    build_query_result_update, value_from_edited_text, QueryUpdateError, QueryUpdateRequest,
};
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn exit_query_cell_edit(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        s.query_edit = None;
        s.query_edit_ignore_blur = true;
        s.query_result_table.update(cx, |t, cx| {
            t.delegate_mut().clear_editing();
            t.refresh(cx);
        });
    }

    pub(crate) fn restore_query_cell(
        &mut self,
        row: usize,
        col: usize,
        original: GridCell,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut().set_cell(row, col, original);
                t.delegate_mut().clear_editing();
                t.refresh(cx);
            });
            s.query_edit = None;
            s.query_edit_ignore_blur = true;
        }
    }

    pub(crate) fn apply_query_cell_display(
        &mut self,
        row: usize,
        col: usize,
        cell: GridCell,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut().set_cell(row, col, cell);
                t.delegate_mut().clear_editing();
                t.refresh(cx);
            });
        }
    }
    pub(crate) fn begin_query_cell_edit(
        &mut self,
        row: usize,
        col: usize,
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
        if let Some(edit) = s.query_edit.as_ref() {
            if edit.row == row && edit.col == col {
                return;
            }
        }
        let Some(cell) = s
            .query_result_table
            .read(cx)
            .delegate()
            .cell(row, col)
            .cloned()
        else {
            return;
        };
        let input = s.query_cell_edit_input.clone();
        let edit_value = if cell.is_null {
            String::new()
        } else {
            cell.display.clone()
        };
        set_input_val(&input, edit_value, window, cx);
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_edit_ignore_blur = true;
            s.query_edit = Some(QueryCellEdit {
                row,
                col,
                original: cell,
            });
            let input_ent = s.query_cell_edit_input.clone();
            s.query_result_table.update(cx, |t, cx| {
                t.delegate_mut()
                    .set_editing(Some((row, col)), Some(input_ent));
                t.refresh(cx);
            });
        }
        Self::focus_input(&input, window, cx);
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_edit_ignore_blur = false;
        }
        cx.notify();
    }

    pub(crate) fn cancel_query_cell_edit(&mut self, cx: &mut Context<Self>) {
        self.exit_query_cell_edit(cx);
        cx.notify();
    }

    pub(crate) fn commit_query_cell_edit(
        &mut self,
        cancelled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if s.query_edit_ignore_blur {
            return;
        }
        let Some(edit) = s.query_edit.clone() else {
            return;
        };
        if cancelled {
            self.exit_query_cell_edit(cx);
            cx.notify();
            return;
        }

        let new_val = read_input_val(&s.query_cell_edit_input, cx);
        let original_text = if edit.original.is_null {
            String::new()
        } else {
            edit.original.display.clone()
        };
        if new_val == original_text {
            self.exit_query_cell_edit(cx);
            cx.notify();
            return;
        }

        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_edit_ignore_blur = true;
        }
        self.try_prepare_query_update(
            PendingQueryUpdate {
                edit,
                new_val,
                set_null: false,
            },
            window,
            cx,
        );
    }

    pub(crate) fn try_prepare_query_update(
        &mut self,
        pending: PendingQueryUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = pending.edit.clone();
        let new_val = pending.new_val.clone();
        let set_null = pending.set_null;
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(result) = s.query_results.get(s.active_result_idx).cloned() else {
            self.exit_query_cell_edit(cx);
            self.show_query_edit_notice(
                t_str(Msg::CannotUpdateCell),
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
                self.exit_query_cell_edit(cx);
                self.show_query_edit_notice(
                    t_str(Msg::CannotUpdateCell),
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

        let request = QueryUpdateRequest {
            dialect: &dialect,
            current_database: &current_db,
            source_sql: source_sql.as_deref(),
            result: &result,
            row_index: edit.row,
            col_index: edit.col,
            new_value: &new_val,
            set_null,
            table_meta: meta.as_ref(),
            object_is_view,
        };

        match build_query_result_update(request) {
            Ok(plan) => {
                let new_cell = if set_null {
                    GridCell::from_value(&ace_core::Value::Null)
                } else if let Some(original) =
                    result.rows.get(edit.row).and_then(|r| r.get(edit.col))
                {
                    GridCell::from_value(&value_from_edited_text(original, &new_val, set_null))
                } else {
                    GridCell::text(new_val.clone())
                };
                self.prompt_query_update(edit, plan.sql, new_cell, cx);
            }
            Err(QueryUpdateError::NeedTableMeta { database, table }) => {
                let db = if database.is_empty() {
                    current_db.clone()
                } else {
                    database
                };
                if db.is_empty() && s.uses_schema_browser() {
                    self.exit_query_cell_edit(cx);
                    self.show_query_edit_notice(
                        t_str(Msg::CannotUpdateCell),
                        tf(Msg::QuerySourceSchemaUnknown, &[("table", &table)]),
                        cx,
                    );
                    return;
                }
                self.fetch_meta_then_prepare(tab_id, db, table, pending, window, cx);
            }
            Err(err) => {
                self.exit_query_cell_edit(cx);
                self.show_query_edit_notice(t_str(Msg::CannotUpdateCell), err.to_string(), cx);
            }
        }
    }

    pub(crate) fn fetch_meta_then_prepare(
        &mut self,
        tab_id: Uuid,
        database: String,
        table: String,
        pending: PendingQueryUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let conn = s.conn.clone();
        let db = database.clone();
        let tbl = table.clone();
        self.set_session_status(tf(Msg::LoadingStructureForTable, &[("table", &table)]), cx);
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading.begin(
                LoadingScope::Query,
                tf(Msg::LoadingTable, &[("table", &table)]),
            );
            s.query_edit_ignore_blur = true;
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { conn.table_meta(&db, &tbl).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Query);
                    match res {
                        Ok(meta) => {
                            s.query_edit_meta = Some(meta);
                            s.query_edit_ignore_blur = false;
                            this.try_prepare_query_update(pending, window, cx);
                        }
                        Err(e) => {
                            this.exit_query_cell_edit(cx);
                            this.show_query_edit_notice(
                                t_str(Msg::CannotUpdateCell),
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

    pub(crate) fn prefetch_query_edit_meta(
        &mut self,
        tab_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        let Some(sql) = Self::current_query_source_sql(s) else {
            return;
        };
        let Ok(table_ref) = ace_sql::updatable_select_table(&sql) else {
            return;
        };
        let Some(database) = Self::resolved_query_result_schema(s, table_ref.database.as_deref())
        else {
            return;
        };
        if Self::query_edit_table_meta(s, &database, &table_ref.table).is_some() {
            return;
        }
        let conn = s.conn.clone();
        let table = table_ref.table;
        cx.spawn_in(window, async move |this, cx| {
            let db = database.clone();
            let tbl = table.clone();
            let res = tokio_rt()
                .spawn(async move { conn.table_meta(&db, &tbl).await })
                .await
                .ok()
                .and_then(Result::ok);
            this.update(cx, |this, cx| {
                if let (Some(s), Some(meta)) = (this.session_by_tab_mut(tab_id), res) {
                    if s.query_edit_meta.as_ref().is_none_or(|existing| {
                        existing.name == meta.name && existing.database == meta.database
                    }) {
                        s.query_edit_meta = Some(meta);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn execute_query_cell_update(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ModalState::ConfirmQueryUpdate {
            sql,
            row,
            col,
            new_cell,
            original,
        }) = self.modal.take()
        else {
            return;
        };
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab().session.as_ref() else {
            self.restore_query_cell(row, col, original, cx);
            return;
        };
        if !s.supports_gui_mutations() {
            self.restore_query_cell(row, col, original, cx);
            return;
        }
        let result_idx = s.active_result_idx;
        let conn = s.conn.clone();
        let sql_clone = sql.clone();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Query, t_str(Msg::UpdatingCell));
            s.status = t_str(Msg::UpdatingCell).to_string();
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { exec_single_sql(&conn, &sql_clone).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Query);
                    match res {
                        Ok(out) if out.affected_rows == 0 => {
                            this.restore_query_cell(row, col, original, cx);
                            if let Some(s) = this.session_by_tab_mut(tab_id) {
                                s.status = t_str(Msg::UpdateDidNotMatchAnyRow).to_string();
                            }
                            if this.active_tab().id == tab_id {
                                this.modal = Some(ModalState::Notice {
                                    title: t_str(Msg::UpdateDidNotChangeAnyRow).to_string(),
                                    message: t_str(Msg::UpdateZeroRowsReverted).to_string(),
                                    tone: NoticeTone::Info,
                                });
                            }
                        }
                        Ok(_) => {
                            if let Some(s) = this.session_by_tab_mut(tab_id) {
                                if let Some(result) = s.query_results.get_mut(result_idx) {
                                    if let Some(value) =
                                        result.rows.get_mut(row).and_then(|r| r.get_mut(col))
                                    {
                                        let set_null = new_cell.is_null;
                                        let text = if set_null {
                                            String::new()
                                        } else {
                                            new_cell.display.clone()
                                        };
                                        *value = value_from_edited_text(value, &text, set_null);
                                    }
                                }
                                s.query_result_table.update(cx, |t, cx| {
                                    t.delegate_mut().set_cell(row, col, new_cell);
                                    t.refresh(cx);
                                });
                                s.status = t_str(Msg::CellUpdated).to_string();
                            }
                        }
                        Err(e) => {
                            this.restore_query_cell(row, col, original, cx);
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::UpdateFailedTitle),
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

    pub(crate) fn prompt_query_update(
        &mut self,
        edit: QueryCellEdit,
        sql: String,
        new_cell: GridCell,
        cx: &mut Context<Self>,
    ) {
        self.apply_query_cell_display(edit.row, edit.col, new_cell.clone(), cx);
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.query_edit = None;
            s.query_edit_ignore_blur = true;
        }
        self.modal = Some(ModalState::ConfirmQueryUpdate {
            sql,
            row: edit.row,
            col: edit.col,
            new_cell,
            original: edit.original,
        });
        cx.notify();
    }
}
