//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::AceApp;
use crate::gui::runtime::{
    exec_single_sql, open_raw_connection, tokio_rt,
    LoggedConnection,
};
use crate::gui::state::LoadingScope;
use crate::i18n::{t_str, Msg};
use ace_core::{AceResult, EngineKind};
use ace_driver::Connection;
use gpui_kit::*;
use std::sync::Arc;

impl AceApp {
    pub(crate) fn exec_ddl_and_reload_table(
        &mut self,
        sql: String,
        ok_msg: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.exec_ddl_sqls(vec![sql], false, ok_msg, window, cx);
    }

    pub(crate) fn exec_ddl_sqls(
        &mut self,
        sqls: Vec<String>,
        editing_existing_column: bool,
        ok_msg: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sqls.is_empty() {
            return;
        }
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let engine = s.info.engine;
        if !s.supports_gui_mutations()
            && !(engine == EngineKind::Oracle && editing_existing_column && sqls.len() == 1)
        {
            return;
        }
        let conn = s.conn.clone();
        let independent_connection = editing_existing_column
            && (engine.is_postgres_family() || engine == EngineKind::Oracle);
        let connection_settings = independent_connection.then(|| {
            let mut info = s.info.clone();
            if engine.is_postgres_family() && !s.current_db.is_empty() {
                info.database = Some(s.current_db.clone());
            }
            (info, s.console.clone(), s.current_db.clone())
        });
        s.loading
            .begin(LoadingScope::Structure, t_str(Msg::ApplyingSchemaChange));
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    if let Some((info, console, database)) = connection_settings {
                        let (connection, tunnel) = open_raw_connection(&info).await?;
                        let connection: Arc<dyn Connection> =
                            Arc::new(LoggedConnection::new(
                                info.clone(),
                                connection,
                                console,
                                database,
                                tunnel,
                            ));
                        let result = if engine.is_postgres_family() && sqls.len() > 1 {
                            connection.execute_ddl_transaction(&sqls).await
                        } else {
                            exec_single_sql(&connection, &sqls[0]).await.map(|_| ())
                        };
                        let _ = connection.close().await;
                        return result;
                    }
                    for sql in &sqls {
                        exec_single_sql(&conn, sql).await?;
                    }
                    AceResult::Ok(())
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Structure);
                    match res {
                        Ok(_) => {
                            s.status = ok_msg.into();
                            if let Some(table) = s.selected_table.clone() {
                                let kind = s.selected_kind;
                                this.select_table_kind_in(tab_id, table, kind, window, cx);
                            }
                        }
                        Err(e) => {
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::OperationFailed),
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
