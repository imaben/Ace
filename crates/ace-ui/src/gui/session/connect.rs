//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::console::ConsoleLog;
use crate::gui::favorites::save_favorite_passwords;
use crate::gui::root::{
    read_input_val, refresh_draft_placeholders, set_input_val,
    AceApp,
};
use crate::gui::runtime::{
    connect_session, expand_home, test_connection,
    tokio_rt,
};
use crate::gui::state::{
    ModalState, NoticeTone,
    WorkspaceSession,
};
use crate::gui::window_tabs::DuplicateTabSnapshot;
use crate::i18n::{t_str, tf, Msg};
#[cfg(windows)]
use crate::i18n::{filter_ops_localized, t};
use crate::views::MainViewTab;
use ace_core::{
    validate_connection, ConnectionInfo, ConnectionMethod, EngineKind, SshOptions,
    SslOptions, TimeZoneMode, VaultOptions,
};
#[cfg(windows)]
use gpui_kit::component::select::{SearchableVec, SelectState};
#[cfg(windows)]
use gpui_kit::component::IndexPath;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn set_engine(
        &mut self,
        engine: EngineKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let port_input = self.active_tab().draft.inputs.port.clone();
        let host_input = self.active_tab().draft.inputs.host.clone();
        let user_input = self.active_tab().draft.inputs.user.clone();
        {
            let d = &mut self.active_tab_mut().draft;
            d.engine = engine;
            d.form_error = None;
            d.test_status = None;
            if engine == EngineKind::Sqlite
                || !ConnectionMethod::for_engine(engine).contains(&d.method)
            {
                d.method = ConnectionMethod::Tcp;
            }
        }
        let default_port = ConnectionInfo::default_port_for_engine(engine);
        if default_port > 0 {
            set_input_val(&port_input, default_port.to_string(), window, cx);
            if read_input_val(&host_input, cx).trim().is_empty() {
                set_input_val(&host_input, "127.0.0.1", window, cx);
            }
            let current_user = read_input_val(&user_input, cx);
            let is_default_user = ["", "root", "postgres", "system"]
                .iter()
                .any(|u| current_user == *u);
            if is_default_user {
                let next_user = engine.default_user();
                if current_user != next_user {
                    set_input_val(&user_input, next_user.to_string(), window, cx);
                }
            }
        }
        refresh_draft_placeholders(&self.active_tab().draft, window, cx);
        cx.notify();
    }

    pub(crate) fn build_form_info(&self, cx: &App) -> ConnectionInfo {
        let d = &self.active_tab().draft;
        let mut info = ConnectionInfo::default();
        if let Some(fav_id) = d.selected_favorite {
            info.id = fav_id;
        }
        info.name = read_input_val(&d.inputs.name, cx);
        info.engine = d.engine;
        info.method = d.method;
        info.host = read_input_val(&d.inputs.host, cx);
        let port = read_input_val(&d.inputs.port, cx);
        let default_port = if d.engine == EngineKind::Oracle && !port.trim().is_empty() {
            0
        } else {
            ConnectionInfo::default_port_for_engine(d.engine)
        };
        info.port = port.trim().parse().unwrap_or(default_port);
        info.user = read_input_val(&d.inputs.user, cx);

        let typed_pwd = read_input_val(&d.inputs.password, cx);
        info.password = if !typed_pwd.is_empty() {
            Some(typed_pwd)
        } else {
            d.retained_password.clone()
        };

        let db = read_input_val(&d.inputs.database, cx);
        info.database = if db.trim().is_empty() { None } else { Some(db) };

        let sock = read_input_val(&d.inputs.socket, cx);
        info.socket_path = if sock.trim().is_empty() {
            None
        } else {
            Some(sock)
        };

        info.color_index = d.color_index;
        if d.engine != EngineKind::Oracle {
            info.timezone = match &d.timezone {
                TimeZoneMode::Fixed(_) => {
                    TimeZoneMode::Fixed(read_input_val(&d.inputs.timezone_fixed, cx))
                }
                other => other.clone(),
            };
            info.use_compression = d.use_compression;
            info.allow_data_local_infile = d.allow_data_local_infile;
            info.enable_cleartext_plugin = d.enable_cleartext_plugin;

            let mut ssl = SslOptions {
                enabled: d.use_ssl || d.method == ConnectionMethod::AwsIam,
                request_rsa_key: d.request_rsa_key,
                verify_server_cert: d.verify_server_cert,
                ..Default::default()
            };
            let ssl_key = read_input_val(&d.inputs.ssl_key, cx);
            let ssl_cert = read_input_val(&d.inputs.ssl_cert, cx);
            let ssl_ca = read_input_val(&d.inputs.ssl_ca, cx);
            if !ssl_key.trim().is_empty() {
                ssl.client_key_path = Some(ssl_key);
            }
            if !ssl_cert.trim().is_empty() {
                ssl.client_cert_path = Some(ssl_cert);
            }
            if !ssl_ca.trim().is_empty() {
                ssl.ca_cert_path = Some(ssl_ca);
            }
            info.ssl = ssl;
        }

        if d.method == ConnectionMethod::SshTunnel {
            let key = read_input_val(&d.inputs.ssh_key, cx);
            let remote = if d.engine == EngineKind::Oracle {
                String::new()
            } else {
                read_input_val(&d.inputs.ssh_remote_socket, cx)
            };
            let ssh_pwd = read_input_val(&d.inputs.ssh_password, cx);
            info.ssh = Some(SshOptions {
                host: read_input_val(&d.inputs.ssh_host, cx),
                port: read_input_val(&d.inputs.ssh_port, cx).parse().unwrap_or(22),
                user: read_input_val(&d.inputs.ssh_user, cx),
                password: if ssh_pwd.is_empty() {
                    None
                } else {
                    Some(ssh_pwd)
                },
                private_key_path: if key.trim().is_empty() {
                    None
                } else {
                    Some(expand_home(key.trim()))
                },
                passphrase: None,
                use_ssh_config: true,
                remote_socket_path: if remote.trim().is_empty() {
                    None
                } else {
                    Some(remote)
                },
            });
        }

        if d.method == ConnectionMethod::AwsIam {
            info.aws.enabled = true;
            let profile = read_input_val(&d.inputs.aws_profile, cx);
            let region = read_input_val(&d.inputs.aws_region, cx);
            info.aws.profile = if profile.trim().is_empty() {
                Some("default".into())
            } else {
                Some(profile)
            };
            info.aws.region = if region.trim().is_empty() {
                None
            } else {
                Some(region)
            };
        }

        if d.method == ConnectionMethod::Vault {
            let vhost = read_input_val(&d.inputs.vault_host, cx);
            let vport = read_input_val(&d.inputs.vault_port, cx)
                .parse()
                .unwrap_or(443);
            let oidc = read_input_val(&d.inputs.vault_oidc, cx);
            let mount = read_input_val(&d.inputs.vault_mount, cx);
            let role = read_input_val(&d.inputs.vault_role, cx);
            info.vault = VaultOptions {
                enabled: true,
                host: if vhost.trim().is_empty() {
                    None
                } else {
                    Some(vhost)
                },
                port: vport,
                oidc_mount: if oidc.trim().is_empty() {
                    None
                } else {
                    Some(oidc)
                },
                mount_path: if mount.trim().is_empty() {
                    None
                } else {
                    Some(mount)
                },
                role: if role.trim().is_empty() {
                    None
                } else {
                    Some(role)
                },
                credentials_path: None,
            };
        }

        if d.engine == EngineKind::Sqlite {
            info.host.clear();
            info.port = 0;
            info.method = ConnectionMethod::Tcp;
        }

        info.sanitize_inputs();
        info
    }
    pub(crate) fn test_active_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab().draft.testing {
            return;
        }
        let info = self.build_form_info(cx);
        if let Err(e) = validate_connection(&info) {
            self.active_tab_mut().draft.form_error = Some(e);
            cx.notify();
            return;
        }
        let tab_id = self.active_tab().id;
        {
            let d = &mut self.active_tab_mut().draft;
            d.testing = true;
            d.form_error = None;
            d.test_status = None;
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { test_connection(&info).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Connection(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.draft.testing = false;
                    match res {
                        Ok(msg) => {
                            tab.draft.test_status =
                                Some((true, tf(Msg::ConnectedWithMsg, &[("msg", &msg)])))
                        }
                        Err(e) => tab.draft.test_status = Some((false, e.to_string())),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn connect_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab().draft.connecting {
            return;
        }
        let info = self.build_form_info(cx);
        let tab_id = self.active_tab().id;
        self.connect_tab(tab_id, info, None, window, cx);
    }

    pub(crate) fn connect_tab(
        &mut self,
        tab_id: Uuid,
        info: ConnectionInfo,
        restore: Option<DuplicateTabSnapshot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.draft.connecting {
            return;
        }
        if let Err(e) = validate_connection(&info) {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.draft.form_error = Some(e);
            }
            cx.notify();
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.draft.connecting = true;
            tab.draft.form_error = None;
            tab.draft.test_status = None;
        }
        cx.notify();

        let console = ConsoleLog::new();
        let console_for_bg = console.clone();
        let info_for_bg = info.clone();
        let oracle_schema = restore
            .as_ref()
            .and_then(|snapshot| snapshot.oracle_schema.clone());

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    connect_session(&info_for_bg, console_for_bg, oracle_schema.as_deref()).await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Connection(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                match res {
                    Ok(bundle) => {
                        // Persist updated password if connecting via an existing saved favorite
                        let saved = this
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .and_then(|tab| tab.draft.selected_favorite)
                            .is_none_or(|id| save_favorite_passwords(id, &info));
                        let mut session = this.build_workspace_session(
                            tab_id,
                            info.clone(),
                            bundle,
                            console,
                            window,
                            cx,
                        );
                        if !saved {
                            session.status = t_str(Msg::FavoritePasswordSaveFailed).to_owned();
                        }
                        if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.draft.connecting = false;
                            tab.session = Some(session);
                        } else {
                            let conn = session.conn;
                            tokio_rt().spawn(async move {
                                let _ = conn.close().await;
                            });
                            cx.notify();
                            return;
                        }
                        if let Some(restore) = restore {
                            this.apply_duplicate_restore(tab_id, restore, window, cx);
                        } else if let Some(session) = this.session_by_tab_mut(tab_id) {
                            let key = session.query_draft_key.clone();
                            let editor = session.query_editor.clone();
                            this.restore_query_draft(&editor, &key, window, cx);
                        }
                    }
                    Err(e) => {
                        if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.draft.connecting = false;
                            tab.draft.form_error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn apply_duplicate_restore(
        &mut self,
        tab_id: Uuid,
        restore: DuplicateTabSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut schema_to_expand: Option<String> = None;
        if let Some(session) = self.session_by_tab_mut(tab_id) {
            session.main_tab = restore.main_tab;
            let editor = session.query_editor.clone();
            if !restore.query_sql.is_empty() {
                editor.update(cx, |e, cx| {
                    e.set_value(restore.query_sql.clone(), window, cx)
                });
            }
            if session.uses_schema_browser() {
                if let Some(schema) = restore.selected_schema.as_deref().filter(|s| !s.is_empty()) {
                    session.current_schema = schema.to_string();
                    if let Some(objs) = session.schema_objects.get(schema).cloned() {
                        session.objects = objs;
                        session.expanded_schemas.insert(schema.to_string());
                    } else if session.schemas.iter().any(|s| s == schema) {
                        schema_to_expand = Some(schema.to_string());
                    }
                }
            }
        }
        if let Some(schema) = schema_to_expand {
            self.expand_schema_in(tab_id, schema, window, cx);
        }
        if let Some(table) = restore.selected_table.filter(|t| !t.is_empty()) {
            let kind = restore.selected_kind.or_else(|| {
                self.session_by_tab_mut(tab_id)
                    .and_then(|s| s.infer_object_kind(s.object_schema(), &table))
            });
            self.select_table_kind_in(tab_id, table, kind, window, cx);
        }
    }
    #[cfg(windows)]
    pub(crate) fn move_workspace_session(
        tab_id: Uuid,
        session: &mut WorkspaceSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI Kit's Select search input subscribes to the window that created it.
        // Recreate these controls with the same committed selections in the new window.
        let databases: Vec<SharedString> =
            session.databases.iter().cloned().map(Into::into).collect();
        let mut filter_columns = vec![t(Msg::CustomWhere)];
        filter_columns.extend(
            session
                .content_columns
                .iter()
                .cloned()
                .map(SharedString::from),
        );
        let filter_ops = filter_ops_localized()
            .into_iter()
            .map(|(label, _)| label.into())
            .collect();
        for (select, items, searchable) in [
            (&mut session.db_select, databases, true),
            (&mut session.filter_col_select, filter_columns, true),
            (&mut session.filter_op_select, filter_ops, false),
        ] {
            let selected = select.read(cx).selected_value().cloned();
            let index = selected
                .and_then(|value| items.iter().position(|item| *item == value))
                .map(IndexPath::new);
            *select = cx.new(|cx| {
                SelectState::new(SearchableVec::new(items), index, window, cx)
                    .searchable(searchable)
            });
        }
        Self::bind_workspace_session(tab_id, session, window, cx);
    }

    pub(crate) fn session_by_tab_mut(&mut self, tab_id: Uuid) -> Option<&mut WorkspaceSession> {
        self.tabs
            .iter_mut()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.session.as_mut())
    }

    pub(crate) fn disconnect_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.active_tab_mut().session.take() {
            if let Some(cancel) = &session.query_cancel {
                cancel.cancel();
            }
            self.save_session_query_draft(&session, cx);
            let conn = session.conn;
            tokio_rt().spawn(async move {
                let _ = conn.close().await;
            });
        }
        self.modal = None;
        cx.notify();
    }

    pub(crate) fn set_main_tab(&mut self, tab: MainViewTab, cx: &mut Context<Self>) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.main_tab = tab;
        }
        cx.notify();
    }

    pub(crate) fn toggle_console(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.console_open = !s.console_open;
        }
        cx.notify();
    }

    pub(crate) fn set_session_status(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.status = msg.into();
        }
        cx.notify();
    }

    /// Show a blocking notice modal on the active tab.
    pub(crate) fn show_notice(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        tone: NoticeTone,
        cx: &mut Context<Self>,
    ) {
        self.modal = Some(ModalState::Notice {
            title: title.into(),
            message: message.into(),
            tone,
        });
        cx.notify();
    }

    /// Show a blocking error notice for the active tab.
    pub(crate) fn show_error_notice(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        self.show_error_notice_for_tab(tab_id, title, detail, cx);
    }

    /// Record an action failure on `tab_id` and show a blocking error modal only
    /// if `tab_id` is still active so background tasks never hijack another tab.
    pub(crate) fn show_error_notice_for_tab(
        &mut self,
        tab_id: Uuid,
        title: impl Into<String>,
        detail: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let title = title.into();
        let detail = detail.into();
        if let Some(s) = self.session_by_tab_mut(tab_id) {
            s.status = format!("{title}: {detail}");
        }
        if self.active_tab().id == tab_id {
            self.modal = Some(ModalState::Notice {
                title,
                message: detail,
                tone: NoticeTone::Error,
            });
        }
        cx.notify();
    }
}
