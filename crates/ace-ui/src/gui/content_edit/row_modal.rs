//! Row edit/insert modal actions.

use crate::gui::field_editors::{
    detect_field_editor_mode, inspect_json, is_geometry_column_type, value_to_write_value,
    write_value_to_preview_value, FieldEditorMode,
};
use crate::gui::root::{new_input, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    run_sql_multi, tokio_rt,
};
use crate::gui::state::{
    LoadingScope, ModalState,
    ObjectAction, RowEditorField, RowEditorModalState,
    WorkspaceSession,
};
use crate::i18n::{t, t_str, tf, Msg};
use ace_core::Value;
use ace_driver::query::CancelToken;
use ace_sql::{
    build_update_row_values, CellWriteValue,
};
use gpui_kit::*;


impl AceApp {
    pub(crate) fn bind_row_editor_subscriptions(
        &mut self,
        row_state: &RowEditorModalState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._modal_subscriptions.clear();
        let filter_sub = cx.subscribe_in(
            &row_state.filter_input,
            window,
            |_this, _, ev: &gpui_kit::component::input::InputEvent, _, cx| {
                if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        self.bind_modal_sub(filter_sub);
        let is_batch = row_state.row_indexes.len() > 1;
        for (idx, field) in row_state.fields.iter().enumerate() {
            let sub = cx.subscribe_in(
                &field.input,
                window,
                move |this, _, ev: &gpui_kit::component::input::InputEvent, _, cx| {
                    if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                        if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                            rs.error = None;
                            if is_batch {
                                if let Some(f) = rs.fields.get_mut(idx) {
                                    f.modified = true;
                                }
                            }
                        }
                        cx.notify();
                    }
                },
            );
            self.bind_modal_sub(sub);
        }
    }

    pub(crate) fn open_edit_row_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((table, row_indexes, page_offset, col_specs)) =
            self.active_tab().session.as_ref().and_then(|s| {
                if !s.can_perform_on_selected(ObjectAction::EditData) {
                    return None;
                }
                let table = s.selected_table.clone()?;
                let mut rows = s.content_table.read(cx).delegate().selected_row_indexes();
                if rows.is_empty() {
                    if let Some((r, _)) = s.selected_cell {
                        rows.push(r);
                    }
                }
                if rows.is_empty() {
                    return None;
                }
                let is_single = rows.len() == 1;
                let single_row = rows[0];
                let specs: Vec<_> = s
                    .content_columns
                    .iter()
                    .enumerate()
                    .map(|(col_ix, col_name)| {
                        let meta = s.table_meta.as_ref().and_then(|m| {
                            m.columns
                                .iter()
                                .find(|c| c.name.eq_ignore_ascii_case(col_name))
                        });
                        let data_type = Self::column_type_for(s, col_ix).unwrap_or_default();
                        let pk = meta.map(|m| m.primary_key).unwrap_or(false);
                        let nullable = meta.map(|m| m.nullable).unwrap_or(true);
                        let auto_inc = meta.map(|m| m.auto_increment).unwrap_or(false);
                        let raw_val = if is_single {
                            Some(Self::raw_cell_value(s, single_row, col_ix, cx))
                        } else {
                            None
                        };
                        (
                            col_ix,
                            col_name.clone(),
                            data_type,
                            pk,
                            nullable,
                            auto_inc,
                            raw_val,
                        )
                    })
                    .collect();
                Some((table, rows, s.page_offset, specs))
            })
        else {
            self.set_session_status(t_str(Msg::SelectARowFirst), cx);
            return;
        };

        let is_batch = row_indexes.len() > 1;
        let filter_input = new_input(window, cx, "", t(Msg::FilterColumns), false);
        let mut fields = Vec::with_capacity(col_specs.len());

        for (col_index, name, data_type, primary_key, nullable, auto_increment, raw_val) in
            col_specs
        {
            let col_ty_opt = if data_type.is_empty() {
                None
            } else {
                Some(data_type.as_str())
            };
            let editor_mode = match &raw_val {
                Some(v) => detect_field_editor_mode(v, col_ty_opt),
                None => detect_field_editor_mode(&Value::Null, col_ty_opt),
            };
            let (original, initial_text, is_null, rich_value) = if let Some(val) = raw_val {
                let write_val = value_to_write_value(&val, col_ty_opt);
                let is_null = val.is_null();
                let use_rich = !is_null
                    && (editor_mode != FieldEditorMode::Text
                        || matches!(&write_val, CellWriteValue::Scalar { raw, .. } if raw.contains('\n')));
                let text = match &val {
                    Value::Null => String::new(),
                    Value::Bytes(_) => String::new(),
                    other if !use_rich => other.to_string(),
                    _ => String::new(),
                };
                let rich = if use_rich {
                    Some(write_val.clone())
                } else {
                    None
                };
                (Some(write_val), text, is_null, rich)
            } else {
                (None, String::new(), false, None)
            };

            let placeholder = if is_batch {
                if data_type.is_empty() {
                    t_str(Msg::FieldValue).to_string()
                } else {
                    data_type.clone()
                }
            } else if data_type.is_empty() {
                String::new()
            } else {
                data_type.clone()
            };
            let input = new_input(window, cx, initial_text.clone(), placeholder, false);
            fields.push(RowEditorField {
                col_index,
                name,
                data_type,
                primary_key,
                nullable,
                auto_increment,
                editor_mode,
                original,
                input,
                rich_value,
                is_null,
                modified: false,
                initial_input_text: initial_text,
                initial_is_null: is_null,
            });
        }

        let state = Box::new(RowEditorModalState {
            table,
            row_indexes,
            page_offset,
            filter_input,
            fields,
            show_sql_preview: false,
            error: None,
        });
        self.bind_row_editor_subscriptions(&state, window, cx);
        self.modal = Some(ModalState::EditRow(state));
        cx.notify();
    }

    pub(crate) fn row_editor_field_is_modified(
        field: &RowEditorField,
        is_batch: bool,
        cx: &App,
    ) -> bool {
        if is_batch {
            return field.modified;
        }
        if field.modified || field.is_null != field.initial_is_null {
            return true;
        }
        if field.rich_value.is_some() {
            return false;
        }
        read_input_val(&field.input, cx) != field.initial_input_text
    }

    pub(crate) fn row_editor_field_write_value(field: &RowEditorField, cx: &App) -> CellWriteValue {
        if field.is_null {
            return CellWriteValue::Null;
        }
        if let Some(rich) = &field.rich_value {
            return rich.clone();
        }
        let col_type = if field.data_type.is_empty() {
            None
        } else {
            Some(field.data_type.clone())
        };
        let raw = read_input_val(&field.input, cx);
        if col_type
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains("json"))
        {
            return CellWriteValue::Json {
                text: raw,
                column_type: col_type,
            };
        }
        if col_type
            .as_deref()
            .is_some_and(|t| is_geometry_column_type(&t.to_ascii_lowercase()))
        {
            return CellWriteValue::Geometry {
                wkt: raw,
                srid: None,
                column_type: col_type,
            };
        }
        CellWriteValue::Scalar {
            raw,
            column_type: col_type,
        }
    }

    pub(crate) fn open_field_editor_from_row(
        &mut self,
        field_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ModalState::EditRow(row_state)) = self.modal.take() else {
            return;
        };
        let Some(field) = row_state.fields.get(field_idx) else {
            self.modal = Some(ModalState::EditRow(row_state));
            return;
        };
        let col_index = field.col_index;
        let col_name = field.name.clone();
        let col_type = if field.data_type.is_empty() {
            None
        } else {
            Some(field.data_type.clone())
        };
        let forced_mode = Some(field.editor_mode);
        let row_ix = row_state.row_indexes.first().copied().unwrap_or(0);
        let current_val = if row_state.row_indexes.len() == 1 || field.modified {
            write_value_to_preview_value(&Self::row_editor_field_write_value(field, cx))
        } else {
            Value::Null
        };

        let editor = self.build_field_editor_state(
            row_ix,
            col_index,
            col_name,
            col_type,
            current_val,
            forced_mode,
            Some(row_state),
            window,
            cx,
        );
        self.modal = Some(ModalState::FieldEditor(Box::new(editor)));
        cx.notify();
    }

    pub(crate) fn revert_row_editor_field(
        &mut self,
        field_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inp_and_text = {
            let Some(ModalState::EditRow(row_state)) = self.modal.as_mut() else {
                return;
            };
            let Some(field) = row_state.fields.get_mut(field_idx) else {
                return;
            };
            field.modified = false;
            field.is_null = field.initial_is_null;
            if let Some(orig) = &field.original {
                let use_rich = !field.initial_is_null
                    && (field.editor_mode != FieldEditorMode::Text
                        || matches!(orig, CellWriteValue::Scalar { raw, .. } if raw.contains('\n')));
                field.rich_value = if use_rich { Some(orig.clone()) } else { None };
            } else {
                field.rich_value = None;
            }
            (field.input.clone(), field.initial_input_text.clone())
        };
        set_input_val(&inp_and_text.0, inp_and_text.1, window, cx);
        cx.notify();
    }

    pub(crate) fn build_row_editor_sql(
        session: &WorkspaceSession,
        row_state: &RowEditorModalState,
        cx: &App,
    ) -> Result<(Vec<String>, usize), String> {
        let is_batch = row_state.row_indexes.len() > 1;
        let assignments: Vec<(String, CellWriteValue)> = row_state
            .fields
            .iter()
            .filter(|f| Self::row_editor_field_is_modified(f, is_batch, cx))
            .map(|f| (f.name.clone(), Self::row_editor_field_write_value(f, cx)))
            .collect();

        if assignments.is_empty() {
            return Err(t_str(Msg::NoColumnsChanged).to_string());
        }

        // Validate JSON fields if inline edited.
        for (col_name, val) in &assignments {
            if let CellWriteValue::Json { text, .. } = val {
                let info = inspect_json(text);
                if !info.valid {
                    return Err(format!(
                        "{col_name}: {}",
                        tf(
                            Msg::JsonInvalidStatus,
                            &[("error", info.error.as_deref().unwrap_or("invalid"))]
                        )
                    ));
                }
            }
        }

        let dialect = session.conn.dialect();
        let db = session.object_schema().to_string();
        let mut statements = Vec::with_capacity(row_state.row_indexes.len());
        for &row_ix in &row_state.row_indexes {
            let (pks, all) = Self::row_value_keys(session, row_ix, cx);
            let sql =
                build_update_row_values(&dialect, &db, &row_state.table, &assignments, &pks, &all)?;
            statements.push(sql);
        }
        Ok((statements, assignments.len()))
    }

    pub(crate) fn commit_edit_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (build_res, conn, offset) = {
            let Some(session) = self.active_tab().session.as_ref() else {
                return;
            };
            let res = match &self.modal {
                Some(ModalState::EditRow(row_state)) => {
                    Self::build_row_editor_sql(session, row_state, cx)
                }
                _ => return,
            };
            (res, session.conn.clone(), session.page_offset)
        };

        let (statements, col_count) = match build_res {
            Ok(v) => v,
            Err(err) => {
                if let Some(ModalState::EditRow(rs)) = self.modal.as_mut() {
                    rs.error = Some(err);
                }
                cx.notify();
                return;
            }
        };

        let row_count = statements.len();
        self.modal = None;
        self._modal_subscriptions.clear();

        let tab_id = self.active_tab().id;
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Content, t_str(Msg::UpdatingRows));
        }
        cx.notify();

        let combined_sql = statements.join(";\n") + ";";
        let cancel = CancelToken::new();
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.active_cancel = Some(cancel.child());
        }
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { run_sql_multi(&conn, &combined_sql, cancel).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                    s.active_cancel = None;
                    match res {
                        Ok(_) => {
                            s.status = if row_count == 1 {
                                tf(Msg::RowUpdatedColumns, &[("count", &col_count.to_string())])
                            } else {
                                tf(
                                    Msg::BatchRowsUpdated,
                                    &[
                                        ("rows", &row_count.to_string()),
                                        ("cols", &col_count.to_string()),
                                    ],
                                )
                            };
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
        if !s.supports_gui_mutations() {
            return;
        }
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
}
