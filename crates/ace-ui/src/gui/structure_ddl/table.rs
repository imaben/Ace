//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::ddl_form::{
    charset_options, collation_options, engine_options, table_from_form, SelectOption,
};
use crate::gui::ddl_messages::ddl_error_message;
use crate::gui::root::{
    new_input, new_select, read_input_val, read_select, replace_select_items, AceApp,
};
use crate::gui::runtime::{
    exec_single_sql, fetch_structure, open_raw_connection, tokio_rt,
    LoggedConnection,
};
use crate::gui::state::{
    object_allows, ConfirmAction, LoadingScope, ModalState, ObjectAction,
};
use crate::i18n::{t, t_str, tf, Msg};
use ace_core::{AceResult, EngineKind};
use ace_driver::meta::ObjectKind;
use ace_driver::Connection;
use gpui_kit::component::select::{SearchableVec, SelectEvent};
use gpui_kit::*;
use std::sync::Arc;

impl AceApp {
    pub(crate) fn open_add_table_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let engine_kind = s.info.engine;
        let catalog = s.ddl_catalog.clone();
        self._modal_subscriptions.clear();

        let engine = new_select(window, cx, engine_options(&catalog), None, false);
        let charset = new_select(
            window,
            cx,
            charset_options(&catalog, catalog.default_charset.as_deref(), None),
            None,
            true,
        );
        let collation = new_select(
            window,
            cx,
            collation_options(
                &catalog,
                None,
                catalog.default_charset.as_deref(),
                catalog.default_collation.as_deref(),
                None,
                true,
            ),
            None,
            true,
        );

        let charset_sub = cx.subscribe_in(
            &charset,
            window,
            |this, _, ev: &SelectEvent<SearchableVec<SelectOption>>, window, cx| {
                let SelectEvent::Confirm(_) = ev;
                this.refresh_add_table_collations(window, cx);
            },
        );
        self.bind_modal_sub(charset_sub);

        self.modal = Some(ModalState::AddTable {
            engine_kind,
            name: new_input(window, cx, "", "new_table", false),
            engine,
            charset,
            collation,
            comment: new_input(window, cx, "", t(Msg::OptionalComment), false),
        });
        self.request_ddl_catalog_refresh(window, cx);
        cx.notify();
    }

    pub(crate) fn refresh_add_table_collations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let catalog = s.ddl_catalog.clone();
        let Some(ModalState::AddTable {
            charset, collation, ..
        }) = self.modal.as_ref()
        else {
            return;
        };
        let selected = read_select(charset, cx);
        let inherited = selected.is_empty();
        let items = collation_options(
            &catalog,
            if inherited {
                None
            } else {
                Some(selected.as_str())
            },
            catalog.default_charset.as_deref(),
            catalog.default_collation.as_deref(),
            None,
            inherited,
        );
        let collation = collation.clone();
        replace_select_items(&collation, items, None, window, cx);
        cx.notify();
    }

    pub(crate) fn commit_add_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::AddTable {
            engine_kind,
            name,
            engine,
            charset,
            collation,
            comment,
        }) = self.modal.take()
        else {
            return;
        };
        self._modal_subscriptions.clear();
        let tbl = read_input_val(&name, cx).trim().to_string();
        if tbl.is_empty() {
            return;
        }
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let spec = table_from_form(
            engine_kind,
            s.object_schema().to_string(),
            tbl.clone(),
            read_select(&engine, cx),
            read_select(&charset, cx),
            read_select(&collation, cx),
            read_input_val(&comment, cx),
        );
        let sqls = match ace_sql::create_table_sqls(&spec) {
            Ok(sqls) => sqls,
            Err(e) => {
                self.show_error_notice(t_str(Msg::CreateTable), ddl_error_message(&e), cx);
                return;
            }
        };
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let conn = s.conn.clone();
        s.loading
            .begin(LoadingScope::Objects, t_str(Msg::CreatingTable));
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    for sql in &sqls {
                        exec_single_sql(&conn, sql).await?;
                    }
                    AceResult::Ok(())
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                let mut created_schema: Option<String> = None;
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    match res {
                        Ok(_) => {
                            s.status = tf(Msg::CreatedTable, &[("table", &tbl)]);
                            created_schema = Some(s.object_schema().to_string());
                        }
                        Err(e) => {
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::CreateTable),
                                e.user_message(),
                                cx,
                            );
                        }
                    }
                }
                if let Some(schema) = created_schema {
                    this.refresh_schema_objects(schema.clone(), window, cx);
                    this.select_sidebar_object(schema, tbl, ObjectKind::Table, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_rename_table_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((schema, tbl, kind)) = self.active_tab().session.as_ref().and_then(|s| {
            let tbl = s.selected_table.clone()?;
            let schema = s.object_schema().to_string();
            let kind = s.resolved_object_kind(&schema, &tbl);
            Some((schema, tbl, kind))
        }) else {
            return;
        };
        self.open_rename_table_modal_for(schema, tbl, kind, window, cx);
    }

    pub(crate) fn open_rename_table_modal_for(
        &mut self,
        schema: String,
        tbl: String,
        kind: Option<ObjectKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (engine, resolved_kind) = {
            let Some(s) = self.active_tab().session.as_ref() else {
                return;
            };
            (s.info.engine, kind.or_else(|| s.resolved_object_kind(&schema, &tbl)))
        };
        let Some(kind) =
            resolved_kind.filter(|k| object_allows(engine, Some(*k), ObjectAction::Rename))
        else {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        };
        self.modal = Some(ModalState::RenameTable {
            schema,
            old_name: tbl.clone(),
            kind,
            new_name: new_input(window, cx, tbl, t(Msg::NewTableName), false),
        });
        cx.notify();
    }

    pub(crate) fn commit_rename_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::RenameTable {
            schema,
            old_name,
            kind,
            new_name,
        }) = self.modal.take()
        else {
            return;
        };
        let new_tbl = read_input_val(&new_name, cx).trim().to_string();
        if new_tbl.is_empty() || new_tbl == old_name {
            return;
        }
        let tab_id = self.active_tab().id;
        let engine = match self.active_tab().session.as_ref() {
            Some(s) => s.info.engine,
            None => return,
        };
        if !object_allows(engine, Some(kind), ObjectAction::Rename) {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        }
        let sql = match kind {
            ObjectKind::Table => ace_sql::rename_table_sql(engine, &schema, &old_name, &new_tbl),
            ObjectKind::View => match ace_sql::rename_view_sql(engine, &schema, &old_name, &new_tbl)
            {
                Some(sql) => sql,
                None => {
                    self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                    return;
                }
            },
            ObjectKind::MaterializedView => {
                match ace_sql::rename_materialized_view_sql(engine, &schema, &old_name, &new_tbl) {
                    Some(sql) => sql,
                    None => {
                        self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                        return;
                    }
                }
            }
            _ => {
                self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                return;
            }
        };
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let conn = s.conn.clone();
        s.loading
            .begin(LoadingScope::Objects, t_str(Msg::RenamingTable));
        cx.notify();

        let schema_for_cb = schema.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { exec_single_sql(&conn, &sql).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                let mut renamed = false;
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    match res {
                        Ok(_) => {
                            s.status = tf(Msg::RenamedTo, &[("name", &new_tbl)]);
                            renamed = true;
                        }
                        Err(e) => {
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::Rename),
                                e.user_message(),
                                cx,
                            );
                        }
                    }
                }
                if renamed {
                    this.retarget_pinned_table(&schema_for_cb, &old_name, &new_tbl);
                    this.refresh_schema_objects(schema_for_cb.clone(), window, cx);
                    this.select_sidebar_object(schema_for_cb, new_tbl, kind, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn request_drop_selected_table(&mut self, cx: &mut Context<Self>) {
        let Some((schema, tbl, kind)) = self.active_tab().session.as_ref().and_then(|s| {
            let tbl = s.selected_table.clone()?;
            let schema = s.object_schema().to_string();
            let kind = s.resolved_object_kind(&schema, &tbl);
            Some((schema, tbl, kind))
        }) else {
            return;
        };
        self.request_drop_table(schema, tbl, kind, cx);
    }

    pub(crate) fn request_drop_table(
        &mut self,
        schema: String,
        tbl: String,
        kind: Option<ObjectKind>,
        cx: &mut Context<Self>,
    ) {
        let (engine, resolved_kind) = {
            let Some(s) = self.active_tab().session.as_ref() else {
                return;
            };
            let k = kind.or_else(|| s.resolved_object_kind(&schema, &tbl));
            (s.info.engine, k)
        };
        let Some(kind) =
            resolved_kind.filter(|k| object_allows(engine, Some(*k), ObjectAction::Drop))
        else {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        };
        let sql = match kind {
            ObjectKind::Table => ace_sql::drop_table_sql(engine, &schema, &tbl),
            ObjectKind::View => format!("DROP VIEW {}", ace_sql::qualify(engine, &schema, &tbl)),
            ObjectKind::MaterializedView => format!(
                "DROP MATERIALIZED VIEW {}",
                ace_sql::qualify(engine, &schema, &tbl)
            ),
            _ => {
                self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
                return;
            }
        };
        let is_view = matches!(kind, ObjectKind::View | ObjectKind::MaterializedView);
        let (title, message, label) = if is_view {
            (
                tf(Msg::DropViewTitle, &[("table", &tbl)]),
                tf(Msg::DropViewMessage, &[("table", &tbl)]),
                t_str(Msg::DropView).to_string(),
            )
        } else {
            (
                tf(Msg::DropTableTitle, &[("table", &tbl)]),
                tf(Msg::DropTableMessage, &[("table", &tbl)]),
                t_str(Msg::DropTable).to_string(),
            )
        };
        self.modal = Some(ModalState::Confirm {
            title,
            message,
            confirm_label: label,
            sql: Some(sql),
            action: ConfirmAction::DropTable {
                schema,
                table: tbl,
                kind,
            },
        });
        cx.notify();
    }

    pub(crate) fn request_truncate_selected_table(&mut self, cx: &mut Context<Self>) {
        let Some((schema, tbl, kind)) = self.active_tab().session.as_ref().and_then(|s| {
            let tbl = s.selected_table.clone()?;
            let schema = s.object_schema().to_string();
            let kind = s.resolved_object_kind(&schema, &tbl);
            Some((schema, tbl, kind))
        }) else {
            return;
        };
        self.request_truncate_table(schema, tbl, kind, cx);
    }

    pub(crate) fn request_truncate_table(
        &mut self,
        schema: String,
        tbl: String,
        kind: Option<ObjectKind>,
        cx: &mut Context<Self>,
    ) {
        let (engine, resolved_kind) = {
            let Some(s) = self.active_tab().session.as_ref() else {
                return;
            };
            let k = kind.or_else(|| s.resolved_object_kind(&schema, &tbl));
            (s.info.engine, k)
        };
        let Some(kind) =
            resolved_kind.filter(|k| object_allows(engine, Some(*k), ObjectAction::Truncate))
        else {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        };
        let sql = ace_sql::truncate_table_sql(engine, &schema, &tbl);
        self.modal = Some(ModalState::Confirm {
            title: tf(Msg::TruncateTableTitle, &[("table", &tbl)]),
            message: tf(Msg::TruncateTableMessage, &[("table", &tbl)]),
            confirm_label: t_str(Msg::Truncate).to_string(),
            sql: Some(sql),
            action: ConfirmAction::TruncateTable {
                schema,
                table: tbl,
                kind,
            },
        });
        cx.notify();
    }

    pub(crate) fn open_duplicate_table_modal_for(
        &mut self,
        schema: String,
        tbl: String,
        kind: Option<ObjectKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (engine, resolved_kind) = {
            let Some(s) = self.active_tab().session.as_ref() else {
                return;
            };
            (s.info.engine, kind.or_else(|| s.resolved_object_kind(&schema, &tbl)))
        };
        let Some(kind) =
            resolved_kind.filter(|k| object_allows(engine, Some(*k), ObjectAction::Duplicate))
        else {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        };
        let default_name = crate::gui::table_list_menu::default_duplicate_table_name(&tbl);
        self.modal = Some(ModalState::DuplicateTable {
            schema,
            old_name: tbl,
            kind,
            new_name: new_input(window, cx, default_name, t(Msg::NewTableName), false),
            copy_content: false,
        });
        cx.notify();
    }

    pub(crate) fn commit_duplicate_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::DuplicateTable {
            schema,
            old_name,
            kind,
            new_name,
            copy_content,
        }) = self.modal.take()
        else {
            return;
        };
        let engine = match self.active_tab().session.as_ref() {
            Some(s) => s.info.engine,
            None => return,
        };
        if !object_allows(engine, Some(kind), ObjectAction::Duplicate) {
            self.set_session_status(t_str(Msg::UnsupportedObjectOperation), cx);
            return;
        }
        let new_tbl = read_input_val(&new_name, cx).trim().to_string();
        if new_tbl.is_empty() || new_tbl == old_name {
            return;
        }
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let engine = s.info.engine;
        let conn = s.conn.clone();
        let session_id = conn.id();
        let oracle_connection = (engine == EngineKind::Oracle)
            .then(|| (s.info.clone(), s.console.clone(), s.current_db.clone()));
        let create_sql = s
            .table_meta
            .as_ref()
            .filter(|m| m.name == old_name && m.database == schema)
            .and_then(|m| m.create_sql.clone());
        let sqls = if oracle_connection.is_some() {
            Vec::new()
        } else {
            match ace_sql::duplicate_table_sqls(
                engine,
                &schema,
                &old_name,
                &new_tbl,
                copy_content,
                create_sql.as_deref(),
            ) {
                Ok(sqls) => sqls,
                Err(e) => {
                    self.show_error_notice(t_str(Msg::DuplicateTable), ddl_error_message(&e), cx);
                    return;
                }
            }
        };
        s.loading
            .begin(LoadingScope::Objects, t_str(Msg::DuplicatingTable));
        cx.notify();

        let schema_for_cb = schema.clone();
        cx.spawn_in(window, async move |this, cx| {
            let source = old_name.clone();
            let destination = new_tbl.clone();
            let namespace = schema.clone();
            let res = tokio_rt()
                .spawn(async move {
                    if let Some((info, console, database)) = oracle_connection {
                        let (connection, tunnel) = open_raw_connection(&info).await?;
                        let connection: Arc<dyn Connection> =
                            Arc::new(LoggedConnection::new(
                                info.clone(),
                                connection,
                                console,
                                database,
                                tunnel,
                            ));
                        let endpoint = ace_sync::Endpoint {
                            connection,
                            namespace,
                        };
                        let result = ace_sync::duplicate_oracle_table(
                            &endpoint,
                            &source,
                            &destination,
                            copy_content,
                        )
                        .await;
                        let _ = endpoint.connection.close().await;
                        return result;
                    }
                    for sql in sqls {
                        exec_single_sql(&conn, &sql).await?;
                    }
                    AceResult::Ok(())
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                let mut duplicated = false;
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    if s.conn.id() != session_id {
                        return;
                    }
                    s.loading.end(LoadingScope::Objects);
                    match res {
                        Ok(_) => {
                            s.status = tf(
                                Msg::TableDuplicated,
                                &[("from", &old_name), ("to", &new_tbl)],
                            );
                            duplicated = true;
                        }
                        Err(e) => {
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::DuplicateTable),
                                e.user_message(),
                                cx,
                            );
                        }
                    }
                }
                if duplicated {
                    this.refresh_schema_objects(schema_for_cb.clone(), window, cx);
                    this.select_sidebar_object(schema_for_cb, new_tbl, kind, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn show_or_copy_create_table_syntax(
        &mut self,
        table: String,
        copy_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let cached = s
            .table_meta
            .as_ref()
            .filter(|m| m.name == table)
            .and_then(|m| m.create_sql.clone())
            .filter(|sql| !sql.is_empty() && sql != "—");
        if let Some(sql) = cached {
            self.finish_create_table_syntax(table, sql, copy_only, cx);
            return;
        }
        let conn = s.conn.clone();
        let db = s.object_schema().to_string();
        let tbl = table.clone();
        let tab_id = self.active_tab().id;
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.loading
                .begin(LoadingScope::Structure, t_str(Msg::FetchingCreateSyntax));
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { fetch_structure(&conn, &db, &tbl).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, _window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Structure);
                }
                match res {
                    Ok((meta, _)) => {
                        if let Some(sql) =
                            meta.create_sql.filter(|sql| !sql.is_empty() && sql != "—")
                        {
                            this.finish_create_table_syntax(table, sql, copy_only, cx);
                        } else if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.status = tf(Msg::CreateTableSyntaxUnavailable, &[("table", &table)]);
                        }
                    }
                    Err(e) => {
                        if let Some(s) = this.session_by_tab_mut(tab_id) {
                            s.status = tf(
                                Msg::CreateTableSyntaxUnavailable,
                                &[("table", &format!("{table}: {e}"))],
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

    fn finish_create_table_syntax(
        &mut self,
        table: String,
        sql: String,
        copy_only: bool,
        cx: &mut Context<Self>,
    ) {
        if copy_only {
            cx.write_to_clipboard(ClipboardItem::new_string(sql));
            self.set_session_status(t_str(Msg::CopiedCreateSyntax), cx);
        } else {
            self.modal = Some(ModalState::CreateTableSyntax { table, sql });
            cx.notify();
        }
    }
}
