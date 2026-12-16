//! Content grid selection and inline cell edits.

use crate::gui::root::{read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    exec_single_sql, tokio_rt,
};
use crate::gui::state::{
    LoadingScope,
    ObjectAction,
    WorkspaceSession,
};
use crate::i18n::{t_str, tf, Msg};
use ace_core::Value;
use ace_sql::{
    build_update_row_values, CellWriteValue,
};
use gpui_kit::*;


impl AceApp {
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

    pub(crate) fn raw_cell_value(
        session: &WorkspaceSession,
        row: usize,
        col: usize,
        cx: &App,
    ) -> Value {
        if let Some(val) = session
            .content_raw
            .as_ref()
            .and_then(|res| res.rows.get(row))
            .and_then(|r| r.get(col))
        {
            return val.clone();
        }
        session
            .content_table
            .read(cx)
            .delegate()
            .cell(row, col)
            .map(|c| {
                if c.is_null {
                    Value::Null
                } else {
                    Value::String(c.display.clone())
                }
            })
            .unwrap_or(Value::Null)
    }

    pub(crate) fn column_type_for(session: &WorkspaceSession, col_index: usize) -> Option<String> {
        let col_name = session.content_columns.get(col_index)?;
        if let Some(meta) = &session.table_meta {
            if let Some(cm) = meta
                .columns
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(col_name))
            {
                let ty = if !cm.full_type.trim().is_empty() {
                    cm.full_type.trim()
                } else {
                    cm.data_type.trim()
                };
                if !ty.is_empty() {
                    return Some(ty.to_string());
                }
            }
        }
        session
            .content_raw
            .as_ref()
            .and_then(|r| r.columns.get(col_index))
            .map(|c| c.data_type.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub(crate) fn row_value_keys(
        session: &WorkspaceSession,
        row_ix: usize,
        cx: &App,
    ) -> (Vec<(String, Value)>, Vec<(String, Value)>) {
        let all: Vec<(String, Value)> = session
            .content_columns
            .iter()
            .enumerate()
            .map(|(i, col)| (col.clone(), Self::raw_cell_value(session, row_ix, i, cx)))
            .collect();

        let pks: Vec<(String, Value)> = session
            .table_meta
            .as_ref()
            .map(|meta| {
                meta.columns
                    .iter()
                    .filter(|c| c.primary_key)
                    .filter_map(|c| {
                        let idx = session
                            .content_columns
                            .iter()
                            .position(|n| n.eq_ignore_ascii_case(&c.name))?;
                        Some((
                            c.name.clone(),
                            Self::raw_cell_value(session, row_ix, idx, cx),
                        ))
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
        let col_type = Self::column_type_for(s, col);
        let write_val = if set_null {
            CellWriteValue::Null
        } else {
            let new_val = read_input_val(&s.cell_edit_input, cx);
            CellWriteValue::Scalar {
                raw: new_val,
                column_type: col_type,
            }
        };
        self.update_cell_typed(row, col, write_val, window, cx);
    }

    pub(crate) fn update_cell_typed(
        &mut self,
        row: usize,
        col: usize,
        value: CellWriteValue,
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
        let Some(col_name) = s.content_columns.get(col).cloned() else {
            return;
        };
        let (pks, all) = Self::row_value_keys(s, row, cx);
        let dialect = s.conn.dialect();
        let db = s.object_schema().to_string();
        let sql = match build_update_row_values(
            &dialect,
            &db,
            &table,
            &[(col_name.clone(), value)],
            &pks,
            &all,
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
}
