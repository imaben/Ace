//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::ddl_form::{
    charset_options, collation_options, SelectOption,
};
use crate::gui::ddl_messages::ddl_error_message;
use crate::gui::root::{
    new_input, new_select, read_input_val, read_select, replace_select_items, AceApp,
};
use crate::gui::runtime::{
    exec_single_sql, tokio_rt,
};
use crate::gui::state::{
    ConfirmAction, LoadingScope, ModalState, NoticeTone,
};
use crate::i18n::{t_str, tf, Msg};
use gpui_kit::component::select::{SearchableVec, SelectEvent};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn open_add_database_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let engine_kind = s.info.engine;
        let catalog = s.ddl_catalog.clone();
        self._modal_subscriptions.clear();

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
                this.refresh_add_database_collations(window, cx);
            },
        );
        self.bind_modal_sub(charset_sub);

        self.modal = Some(ModalState::AddDatabase {
            engine_kind,
            name: new_input(window, cx, "", "new_database", false),
            charset,
            collation,
        });
        self.request_ddl_catalog_refresh(window, cx);
        cx.notify();
    }

    pub(crate) fn refresh_add_database_collations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let catalog = s.ddl_catalog.clone();
        let Some(ModalState::AddDatabase {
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

    pub(crate) fn request_drop_current_database(&mut self, cx: &mut Context<Self>) {
        let Some(db) = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.current_db.clone())
            .filter(|d| !d.is_empty())
        else {
            return;
        };
        let sql = self
            .active_tab()
            .session
            .as_ref()
            .and_then(|s| ace_sql::drop_database_sql(s.info.engine, &db).ok());
        self.modal = Some(ModalState::Confirm {
            title: tf(Msg::DropDatabaseTitle, &[("db", &db)]),
            message: tf(Msg::DropDatabaseMessage, &[("db", &db)]),
            confirm_label: t_str(Msg::DropDatabase).to_string(),
            sql,
            action: ConfirmAction::DropDatabase(db),
        });
        cx.notify();
    }

    pub(crate) fn commit_add_database(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::AddDatabase {
            engine_kind,
            name,
            charset,
            collation,
        }) = self.modal.take()
        else {
            return;
        };
        self._modal_subscriptions.clear();
        let db_name = read_input_val(&name, cx).trim().to_string();
        if db_name.is_empty() {
            return;
        }
        let cs = read_select(&charset, cx);
        let col = read_select(&collation, cx);
        let sql = match ace_sql::create_database_sql(engine_kind, &db_name, Some(&cs), Some(&col)) {
            Ok(sql) => sql,
            Err(err) => {
                self.show_notice(
                    t_str(Msg::CreateDatabase),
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
            .begin(LoadingScope::Objects, t_str(Msg::CreatingDatabase));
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
                            s.status = tf(Msg::CreatedDatabase, &[("db", &db_name)]);
                            this.refresh_databases_and_tables(window, cx);
                        }
                        Err(e) => {
                            this.show_error_notice_for_tab(
                                tab_id,
                                t_str(Msg::CreateDatabase),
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
