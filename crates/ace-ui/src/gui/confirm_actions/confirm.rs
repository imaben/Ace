//! Confirm modal execution and close/bind helpers.

use crate::gui::ddl_messages::ddl_error_message;
use crate::gui::root::AceApp;
use crate::gui::runtime::{
    exec_single_sql, tokio_rt,
};
use crate::gui::state::{
    ConfirmAction, LoadingScope,
    ModalState, NoticeTone,
};
use crate::i18n::{t_str, tf, Msg};
use ace_core::EngineKind;
use ace_store::{delete_password, save_favorites};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn execute_confirm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.modal, Some(ModalState::ConfirmQueryUpdate { .. })) {
            self.execute_query_cell_update(window, cx);
            return;
        }
        if matches!(self.modal, Some(ModalState::ConfirmQueryDelete { .. })) {
            self.execute_query_result_delete(window, cx);
            return;
        }
        if matches!(self.modal, Some(ModalState::Notice { .. })) {
            self.modal = None;
            cx.notify();
            return;
        }
        let Some(ModalState::Confirm { action, .. }) = self.modal.take() else {
            return;
        };
        if !matches!(
            action,
            ConfirmAction::CloseWindow | ConfirmAction::QuitApp | ConfirmAction::DeleteFavorite(_)
        ) && self
            .active_tab()
            .session
            .as_ref()
            .is_some_and(|s| !s.supports_gui_mutations())
        {
            cx.notify();
            return;
        }
        match action {
            ConfirmAction::CloseWindow => {
                self.confirm_close_window(window, cx);
            }
            ConfirmAction::QuitApp => {
                self.confirm_quit_app(cx);
            }
            ConfirmAction::DeleteFavorite(id) => {
                self.favorites.remove(id);
                let database_removed = delete_password(&id.to_string()).is_ok();
                let ssh_removed = delete_password(&format!("{id}:ssh")).is_ok();
                let d = &mut self.active_tab_mut().draft;
                if d.selected_favorite == Some(id) {
                    d.selected_favorite = None;
                    d.retained_password = None;
                }
                if d.selected_group == Some(id) {
                    d.selected_group = None;
                }
                let _ = save_favorites(&self.favorites);
                if !database_removed || !ssh_removed {
                    self.modal = Some(ModalState::Notice {
                        tone: NoticeTone::Error,
                        title: t_str(Msg::FavoritePasswordDeleteFailed).to_owned(),
                        message: t_str(Msg::FavoritePasswordDeleteDetails).to_owned(),
                    });
                }
                cx.notify();
            }
            ConfirmAction::DropDatabase(db) => {
                let engine = self
                    .active_tab()
                    .session
                    .as_ref()
                    .map(|s| s.info.engine)
                    .unwrap_or(EngineKind::Mysql);
                let sql = match ace_sql::drop_database_sql(engine, &db) {
                    Ok(sql) => sql,
                    Err(err) => {
                        self.show_notice(
                            t_str(Msg::DropDatabase),
                            ddl_error_message(&err),
                            NoticeTone::Info,
                            cx,
                        );
                        return;
                    }
                };
                let tab_id = self.active_tab().id;
                let Some(s) = self.active_tab_mut().session.as_mut() else {
                    return;
                };
                let conn = s.conn.clone();
                s.loading
                    .begin(LoadingScope::Objects, t_str(Msg::DroppingDatabase));
                cx.notify();
                cx.spawn_in(window, async move |this, cx| {
                    let res = tokio_rt()
                        .spawn(async move { exec_single_sql(&conn, &sql).await })
                        .await
                        .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
                    this.update_in(cx, |this, window, cx| {
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.loading.end(LoadingScope::Objects);
                            match res {
                                Ok(_) => this.refresh_databases_and_tables(window, cx),
                                Err(e) => {
                                    this.show_error_notice_for_tab(
                                        tab_id,
                                        t_str(Msg::DropDatabase),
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
            ConfirmAction::DropTable {
                schema,
                table,
                kind,
            } => {
                let engine = match self.active_tab().session.as_ref() {
                    Some(s) => s.info.engine,
                    None => return,
                };
                if !crate::gui::state::object_allows(
                    engine,
                    Some(kind),
                    crate::gui::state::ObjectAction::Drop,
                ) {
                    self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                    return;
                }
                let tab_id = self.active_tab().id;
                let Some(s) = self.active_tab_mut().session.as_mut() else {
                    return;
                };
                let sql = match kind {
                    ace_driver::meta::ObjectKind::Table => {
                        ace_sql::drop_table_sql(s.info.engine, &schema, &table)
                    }
                    ace_driver::meta::ObjectKind::View => format!(
                        "DROP VIEW {}",
                        ace_sql::qualify(s.info.engine, &schema, &table)
                    ),
                    ace_driver::meta::ObjectKind::MaterializedView => format!(
                        "DROP MATERIALIZED VIEW {}",
                        ace_sql::qualify(s.info.engine, &schema, &table)
                    ),
                    _ => return,
                };
                let conn = s.conn.clone();
                s.loading
                    .begin(LoadingScope::Objects, t_str(Msg::DroppingTable));
                cx.notify();

                let schema_for_cb = schema.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let res = tokio_rt()
                        .spawn(async move { exec_single_sql(&conn, &sql).await })
                        .await
                        .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
                    this.update_in(cx, |this, window, cx| {
                        let mut dropped = false;
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.loading.end(LoadingScope::Objects);
                            match res {
                                Ok(_) => {
                                    if s.object_schema() == schema_for_cb
                                        && s.selected_table.as_deref() == Some(table.as_str())
                                        && s.selected_kind.is_none_or(|k| k == kind)
                                    {
                                        s.selected_table = None;
                                        s.selected_kind = None;
                                        s.table_meta = None;
                                        s.triggers.clear();
                                    }
                                    s.status = tf(Msg::DroppedTable, &[("table", &table)]);
                                    dropped = true;
                                }
                                Err(e) => {
                                    this.show_error_notice_for_tab(
                                        tab_id,
                                        t_str(Msg::DropTable),
                                        e.user_message(),
                                        cx,
                                    );
                                }
                            }
                        }
                        if dropped {
                            this.unpin_table_if_pinned(&schema_for_cb, &table);
                            this.refresh_schema_objects(schema_for_cb, window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            ConfirmAction::TruncateTable {
                schema,
                table,
                kind,
            } => {
                let engine = match self.active_tab().session.as_ref() {
                    Some(s) => s.info.engine,
                    None => return,
                };
                if !crate::gui::state::object_allows(
                    engine,
                    Some(kind),
                    crate::gui::state::ObjectAction::Truncate,
                ) {
                    self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                    return;
                }
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql = ace_sql::truncate_table_sql(s.info.engine, &schema, &table);
                self.exec_and_reload_content(sql, t_str(Msg::TableTruncated), window, cx);
            }
            ConfirmAction::DropColumn { table, column } => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql =
                    ace_sql::drop_column_sql(s.info.engine, s.object_schema(), &table, &column);
                self.exec_ddl_and_reload_table(sql, t_str(Msg::ColumnDropped), window, cx);
            }
            ConfirmAction::DropIndex {
                table,
                index,
                primary,
                unique_constraint,
            } => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql = match ace_sql::drop_index_sql(
                    s.info.engine,
                    s.object_schema(),
                    &table,
                    &index,
                    primary,
                    unique_constraint,
                ) {
                    Ok(sql) => sql,
                    Err(err) => {
                        self.show_notice(
                            t_str(Msg::DropIndex),
                            ddl_error_message(&err),
                            NoticeTone::Info,
                            cx,
                        );
                        return;
                    }
                };
                self.exec_ddl_and_reload_table(sql, t_str(Msg::IndexDropped), window, cx);
            }
            ConfirmAction::DropForeignKey { table, constraint } => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql = match ace_sql::drop_foreign_key_sql(
                    s.info.engine,
                    s.object_schema(),
                    &table,
                    &constraint,
                ) {
                    Ok(sql) => sql,
                    Err(err) => {
                        self.show_notice(
                            t_str(Msg::ForeignKeyDropped),
                            ddl_error_message(&err),
                            NoticeTone::Info,
                            cx,
                        );
                        return;
                    }
                };
                self.exec_ddl_and_reload_table(sql, t_str(Msg::ForeignKeyDropped), window, cx);
            }
            ConfirmAction::DropTrigger { table, trigger } => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql =
                    ace_sql::drop_trigger_sql(s.info.engine, s.object_schema(), &table, &trigger);
                self.exec_ddl_and_reload_table(sql, t_str(Msg::TriggerDropped), window, cx);
            }
            ConfirmAction::DeleteRow { table, row_ix } => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let (pks, all) = Self::row_keys(s, row_ix, cx);
                match ace_sql::build_delete_row(
                    &s.conn.dialect(),
                    s.object_schema(),
                    &table,
                    &pks,
                    &all,
                ) {
                    Ok(sql) => {
                        self.exec_and_reload_content(sql, t_str(Msg::RowDeleted), window, cx)
                    }
                    Err(e) => self.set_session_status(e, cx),
                }
            }
        }
    }

    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) {
        match self.modal.as_ref() {
            Some(ModalState::Export { job: Some(_), .. }) => {
                self.cancel_export(cx);
                return;
            }
            Some(ModalState::ImportCsv(dialog)) if dialog.cancel_if_running() => {
                cx.notify();
                return;
            }
            _ => {}
        }
        match self.modal.take() {
            Some(ModalState::ConfirmQueryUpdate {
                row, col, original, ..
            }) => {
                self.restore_query_cell(row, col, original, cx);
            }
            Some(ModalState::FieldEditor(mut editor)) => {
                if let Some(parent_row) = editor.return_to_row.take() {
                    self.modal = Some(ModalState::EditRow(parent_row));
                    cx.notify();
                    return;
                }
            }
            _ => {}
        }
        self.modal = None;
        self._modal_subscriptions.clear();
        cx.notify();
    }

    pub(crate) fn bind_modal_sub(&mut self, sub: Subscription) {
        self._modal_subscriptions.push(sub);
    }
}
