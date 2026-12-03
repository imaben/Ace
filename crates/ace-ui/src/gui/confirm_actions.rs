//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::data_grid::{AceGridDelegate, GridCell};
use crate::gui::ddl_messages::ddl_error_message;
use crate::gui::root::{new_input, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{exec_single_sql, expand_home, export_data, import_sql_file, tokio_rt};
use crate::gui::state::{
    sorted_variables, ConfirmAction, LoadingScope, ModalState, ServerToolsTab,
};
use crate::i18n::{t, t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_core::EngineKind;
use ace_io::ExportFormat;
use ace_store::{delete_password, save_favorites};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::table::{TableEvent, TableState};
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
        match action {
            ConfirmAction::CloseWindow => {
                self.confirm_close_window(window, cx);
            }
            ConfirmAction::QuitApp => {
                self.confirm_quit_app(cx);
            }
            ConfirmAction::DeleteFavorite(id) => {
                self.favorites.remove(id);
                let _ = delete_password(&id.to_string());
                let _ = delete_password(&format!("{id}:ssh"));
                let d = &mut self.active_tab_mut().draft;
                if d.selected_favorite == Some(id) {
                    d.selected_favorite = None;
                    d.retained_password = None;
                }
                if d.selected_group == Some(id) {
                    d.selected_group = None;
                }
                let _ = save_favorites(&self.favorites);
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
                        self.modal = Some(ModalState::Notice {
                            title: t_str(Msg::DropDatabase).to_string(),
                            message: ddl_error_message(&err),
                        });
                        cx.notify();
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
                                    s.status = tf(Msg::DropDbFailed, &[("error", &e.to_string())])
                                }
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            ConfirmAction::DropTable(table) => {
                let tab_id = self.active_tab().id;
                let Some(s) = self.active_tab_mut().session.as_mut() else {
                    return;
                };
                let sql = ace_sql::drop_table_sql(s.info.engine, s.object_schema(), &table);
                let conn = s.conn.clone();
                s.loading
                    .begin(LoadingScope::Objects, t_str(Msg::DroppingTable));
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
                                Ok(_) => {
                                    s.selected_table = None;
                                    s.table_meta = None;
                                    s.status = tf(Msg::DroppedTable, &[("table", &table)]);
                                    this.refresh_current_database_objects(window, cx);
                                }
                                Err(e) => {
                                    s.status =
                                        tf(Msg::DropTableFailed, &[("error", &e.to_string())])
                                }
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            ConfirmAction::TruncateTable(table) => {
                let Some(s) = self.active_tab().session.as_ref() else {
                    return;
                };
                let sql = ace_sql::truncate_table_sql(s.info.engine, s.object_schema(), &table);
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
                        self.modal = Some(ModalState::Notice {
                            title: t_str(Msg::DropIndex).to_string(),
                            message: ddl_error_message(&err),
                        });
                        cx.notify();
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
                        self.modal = Some(ModalState::Notice {
                            title: t_str(Msg::ForeignKeyDropped).to_string(),
                            message: ddl_error_message(&err),
                        });
                        cx.notify();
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
        if let Some(ModalState::ConfirmQueryUpdate {
            row, col, original, ..
        }) = self.modal.take()
        {
            self.restore_query_cell(row, col, original, cx);
        }
        self.modal = None;
        self._modal_subscriptions.clear();
        cx.notify();
    }

    pub(crate) fn bind_modal_sub(&mut self, sub: Subscription) {
        self._modal_subscriptions.push(sub);
    }

    // ─── Custom Query Execution, Formatting, History & Favorites ────────────
    pub(crate) fn open_export_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let (source_label, table_name, result) = if s.main_tab == MainViewTab::CustomQuery {
            if let Some(res) = s.query_results.get(s.active_result_idx).cloned() {
                (t_str(Msg::QueryResult).to_string(), None, res)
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
        } else {
            self.set_session_status(t_str(Msg::SelectTableOrRunQueryFirst), cx);
            return;
        };
        let default_name = table_name.as_deref().unwrap_or("export");
        let default_path = expand_home(&format!("~/Desktop/{default_name}.sql"));
        self.modal = Some(ModalState::Export {
            source_label,
            table_name,
            result,
            path: new_input(window, cx, default_path, "~/Desktop/export.sql", false),
            format: ExportFormat::Sql,
            gzip: false,
            status: None,
        });
        cx.notify();
    }

    pub(crate) fn set_export_format(
        &mut self,
        fmt: ExportFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ext = match fmt {
            ExportFormat::Sql => "sql",
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Xml => "xml",
            ExportFormat::Html => "html",
            ExportFormat::Dot => "dot",
        };
        let path_ent = match self.modal.as_mut() {
            Some(ModalState::Export { format, path, .. }) => {
                *format = fmt;
                path.clone()
            }
            _ => return,
        };
        let cur = read_input_val(&path_ent, cx);
        let updated = match cur.rfind('.') {
            Some(pos) => format!("{}.{ext}", &cur[..pos]),
            None => format!("{cur}.{ext}"),
        };
        set_input_val(&path_ent, updated, window, cx);
        cx.notify();
    }

    pub(crate) fn commit_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (path_str, result, table_name, format, gzip) = match &self.modal {
            Some(ModalState::Export {
                path,
                result,
                table_name,
                format,
                gzip,
                ..
            }) => (
                read_input_val(path, cx),
                result.clone(),
                table_name.clone(),
                *format,
                *gzip,
            ),
            _ => return,
        };
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    export_data(&path_str, &result, table_name.as_deref(), format, gzip).await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Io(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(ModalState::Export { status, .. }) = this.modal.as_mut() {
                    *status = Some(match res {
                        Ok(n) => tf(Msg::ExportedRowsSuccessfully, &[("count", &n.to_string())]),
                        Err(e) => tf(Msg::ExportFailed, &[("error", &e.to_string())]),
                    });
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = Some(ModalState::ImportSql {
            path: new_input(window, cx, "", "~/Desktop/dump.sql", false),
            running: false,
            status: None,
        });
        cx.notify();
    }

    pub(crate) fn commit_import_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path_str = match self.modal.as_mut() {
            Some(ModalState::ImportSql {
                path,
                running,
                status,
            }) => {
                if *running {
                    return;
                }
                *running = true;
                *status = Some(t_str(Msg::Importing).to_string());
                read_input_val(path, cx)
            }
            _ => return,
        };
        let Some(conn) = self.active_tab().session.as_ref().map(|s| s.conn.clone()) else {
            return;
        };
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { import_sql_file(&conn, &path_str).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Io(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(ModalState::ImportSql {
                    running, status, ..
                }) = this.modal.as_mut()
                {
                    *running = false;
                    match res {
                        Ok((n, ms)) => {
                            *status = Some(tf(
                                Msg::ImportedStatements,
                                &[("count", &n.to_string()), ("ms", &ms.to_string())],
                            ));
                            this.refresh_current_database_objects(window, cx);
                        }
                        Err(e) => {
                            *status = Some(tf(Msg::ImportFailed, &[("error", &e.to_string())]))
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_server_tools_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let proc_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::NoActiveProcesses), false),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
        });
        let proc_sub = cx.subscribe_in(
            &proc_table,
            window,
            |this, _, ev: &TableEvent, _window, cx| {
                if let TableEvent::SelectRow(r) = ev {
                    if let Some(ModalState::ServerTools {
                        selected_proc_row, ..
                    }) = this.modal.as_mut()
                    {
                        *selected_proc_row = Some(*r);
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(proc_sub);

        let var_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::NoServerVariables), false),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
        });
        let user_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::NoUsersVisible), false),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
        });

        let var_filter = new_input(window, cx, "", t(Msg::FilterVariables), false);
        let vf_sub = cx.subscribe_in(
            &var_filter,
            window,
            |this, _, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    this.filter_server_variables(cx);
                }
            },
        );
        self._subscriptions.push(vf_sub);

        self.modal = Some(ModalState::ServerTools {
            tab: ServerToolsTab::Processes,
            loading: true,
            processes: Vec::new(),
            variables: Vec::new(),
            var_filter,
            users: Vec::new(),
            proc_table,
            var_table,
            user_table,
            selected_proc_row: None,
            error: None,
        });
        cx.notify();
        self.refresh_server_tools(window, cx);
    }

    pub(crate) fn refresh_server_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.active_tab().session.as_ref().map(|s| s.conn.clone()) else {
            return;
        };
        if let Some(ModalState::ServerTools { loading, error, .. }) = self.modal.as_mut() {
            *loading = true;
            *error = None;
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let (procs, vars, users) = tokio_rt()
                .spawn(async move {
                    let p = conn.process_list().await.unwrap_or_default();
                    let v = conn.server_variables().await.unwrap_or_default();
                    let u = conn.list_users().await.unwrap_or_default();
                    (p, sorted_variables(v), u)
                })
                .await
                .unwrap_or_default();

            this.update_in(cx, |this, _window, cx| {
                if let Some(ModalState::ServerTools {
                    loading,
                    processes,
                    variables,
                    users: ulist,
                    proc_table,
                    user_table,
                    ..
                }) = this.modal.as_mut()
                {
                    *loading = false;
                    *processes = procs.clone();
                    *variables = vars;
                    *ulist = users.clone();

                    let p_headers = vec![
                        t_str(Msg::ColId).to_string(),
                        t_str(Msg::ColUser).to_string(),
                        t_str(Msg::ColHost).to_string(),
                        t_str(Msg::ColDb).to_string(),
                        t_str(Msg::ColCommand).to_string(),
                        t_str(Msg::ColTimeSeconds).to_string(),
                        t_str(Msg::ColState).to_string(),
                        t_str(Msg::ColInfo).to_string(),
                    ];
                    let p_rows: Vec<Vec<GridCell>> = procs
                        .into_iter()
                        .map(|p| {
                            vec![
                                GridCell::text(p.id.to_string()),
                                GridCell::text(p.user),
                                GridCell::text(p.host),
                                GridCell::text(p.database.unwrap_or_default()),
                                GridCell::text(p.command),
                                GridCell::text(p.time_secs.to_string()),
                                GridCell::text(p.state.unwrap_or_default()),
                                GridCell::text(p.info.unwrap_or_default()),
                            ]
                        })
                        .collect();
                    proc_table.update(cx, |t, cx| {
                        t.delegate_mut().set_data(p_headers, p_rows, None, false);
                        t.refresh(cx);
                    });

                    let u_headers = vec![
                        t_str(Msg::ColUser).to_string(),
                        t_str(Msg::ColHost).to_string(),
                    ];
                    let u_rows: Vec<Vec<GridCell>> = users
                        .into_iter()
                        .map(|u| vec![GridCell::text(u.user), GridCell::text(u.host)])
                        .collect();
                    user_table.update(cx, |t, cx| {
                        t.delegate_mut().set_data(u_headers, u_rows, None, false);
                        t.refresh(cx);
                    });
                }
                this.filter_server_variables(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn filter_server_variables(&mut self, cx: &mut Context<Self>) {
        let Some(ModalState::ServerTools {
            variables,
            var_filter,
            var_table,
            ..
        }) = self.modal.as_ref()
        else {
            return;
        };
        let q = read_input_val(var_filter, cx).to_lowercase();
        let headers = vec![
            t_str(Msg::Variable).to_string(),
            t_str(Msg::Value).to_string(),
        ];
        let rows: Vec<Vec<GridCell>> = variables
            .iter()
            .filter(|(k, v)| {
                q.is_empty() || k.to_lowercase().contains(&q) || v.to_lowercase().contains(&q)
            })
            .map(|(k, v)| vec![GridCell::text(k.clone()), GridCell::text(v.clone())])
            .collect();
        var_table.update(cx, |t, cx| {
            t.delegate_mut().set_data(headers, rows, None, false);
            t.refresh(cx);
        });
    }

    pub(crate) fn kill_selected_process(
        &mut self,
        kill_conn: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pid = match &self.modal {
            Some(ModalState::ServerTools {
                processes,
                selected_proc_row: Some(r),
                ..
            }) => processes.get(*r).map(|p| p.id),
            _ => None,
        };
        let Some(pid) = pid else {
            return;
        };
        let Some(conn) = self.active_tab().session.as_ref().map(|s| s.conn.clone()) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    if kill_conn {
                        conn.kill_connection(pid).await
                    } else {
                        conn.kill_query(pid).await
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                if let Err(e) = res {
                    if let Some(ModalState::ServerTools { error, .. }) = this.modal.as_mut() {
                        *error = Some(e.to_string());
                    }
                } else {
                    this.refresh_server_tools(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
