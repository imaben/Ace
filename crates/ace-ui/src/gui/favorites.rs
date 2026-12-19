//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

mod manage;
mod navigation;
use crate::gui::root::{
    new_input, read_input_val, refresh_draft_placeholders, set_input_val, AceApp,
};
use crate::gui::runtime::expand_home;
use crate::gui::state::ModalState;
use crate::i18n::{tf, Msg};
use ace_core::{ConnectionInfo, TimeZoneMode};
use ace_store::{export_favorites_plist, import_favorites_plist, load_password};
use gpui_kit::*;
pub(crate) use navigation::{NameAction, Switch};

impl AceApp {
    pub(crate) fn load_favorite(
        &mut self,
        info: &ConnectionInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Retrieve saved passwords from local credential store (falling back to in-struct password)
        let saved_pwd = load_password(&info.id.to_string()).ok().flatten();
        let resolved_pwd = saved_pwd.or_else(|| info.password.clone());
        let saved_ssh_pwd = load_password(&format!("{}:ssh", info.id)).ok().flatten();

        let parent = self.favorites.parent_of(info.id);
        let saved = self.favorites.node(info.id).is_some();
        let (
            name_in,
            host_in,
            port_in,
            user_in,
            pwd_in,
            db_in,
            sock_in,
            ssh_host_in,
            ssh_user_in,
            ssh_port_in,
            ssh_key_in,
            ssh_remote_in,
            ssh_pwd_in,
            aws_prof_in,
            aws_reg_in,
            v_host_in,
            v_port_in,
            v_oidc_in,
            v_mount_in,
            v_role_in,
            ssl_key_in,
            ssl_cert_in,
            ssl_ca_in,
            tz_in,
        ) = {
            let d = &mut self.active_tab_mut().draft;
            d.selected_favorite = saved.then_some(info.id);
            d.selected_group = parent;
            d.sidebar_group = None;
            d.new_connection = false;
            d.engine = info.engine;
            d.method = info.method;
            d.form_tab = crate::gui::state::ConnectionFormTab::General;
            d.color_index = info.color_index;
            d.timezone = info.timezone.clone();
            d.use_ssl = info.ssl.enabled;
            d.verify_server_cert = info.ssl.verify_server_cert;
            d.request_rsa_key = info.ssl.request_rsa_key;
            d.allow_data_local_infile = info.allow_data_local_infile;
            d.enable_cleartext_plugin = info.enable_cleartext_plugin;
            d.use_compression = info.use_compression;
            d.stale = false;
            d.had_database_password = resolved_pwd.as_ref().is_some_and(|v| !v.is_empty());
            d.had_ssh_password =
                info.ssh.is_some() && saved_ssh_pwd.as_ref().is_some_and(|v| !v.is_empty());
            d.form_error = None;
            d.test_status = None;
            (
                d.inputs.name.clone(),
                d.inputs.host.clone(),
                d.inputs.port.clone(),
                d.inputs.user.clone(),
                d.inputs.password.clone(),
                d.inputs.database.clone(),
                d.inputs.socket.clone(),
                d.inputs.ssh_host.clone(),
                d.inputs.ssh_user.clone(),
                d.inputs.ssh_port.clone(),
                d.inputs.ssh_key.clone(),
                d.inputs.ssh_remote_socket.clone(),
                d.inputs.ssh_password.clone(),
                d.inputs.aws_profile.clone(),
                d.inputs.aws_region.clone(),
                d.inputs.vault_host.clone(),
                d.inputs.vault_port.clone(),
                d.inputs.vault_oidc.clone(),
                d.inputs.vault_mount.clone(),
                d.inputs.vault_role.clone(),
                d.inputs.ssl_key.clone(),
                d.inputs.ssl_cert.clone(),
                d.inputs.ssl_ca.clone(),
                d.inputs.timezone_fixed.clone(),
            )
        };

        set_input_val(&name_in, info.name.clone(), window, cx);
        set_input_val(&host_in, info.host.clone(), window, cx);
        set_input_val(
            &port_in,
            if info.port == 0 {
                ConnectionInfo::default_port_for_engine(info.engine).to_string()
            } else {
                info.port.to_string()
            },
            window,
            cx,
        );
        set_input_val(&user_in, info.user.clone(), window, cx);
        set_input_val(&pwd_in, resolved_pwd.unwrap_or_default(), window, cx);
        set_input_val(
            &db_in,
            info.database.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(
            &sock_in,
            info.socket_path.clone().unwrap_or_default(),
            window,
            cx,
        );

        if let Some(ssh) = &info.ssh {
            set_input_val(&ssh_host_in, ssh.host.clone(), window, cx);
            set_input_val(&ssh_user_in, ssh.user.clone(), window, cx);
            set_input_val(&ssh_port_in, ssh.port.to_string(), window, cx);
            set_input_val(
                &ssh_key_in,
                ssh.private_key_path.clone().unwrap_or_default(),
                window,
                cx,
            );
            set_input_val(
                &ssh_remote_in,
                ssh.remote_socket_path.clone().unwrap_or_default(),
                window,
                cx,
            );
            set_input_val(
                &ssh_pwd_in,
                saved_ssh_pwd
                    .or_else(|| ssh.password.clone())
                    .unwrap_or_default(),
                window,
                cx,
            );
        } else {
            for input in [
                ssh_host_in,
                ssh_user_in,
                ssh_key_in,
                ssh_remote_in,
                ssh_pwd_in,
            ] {
                set_input_val(&input, "", window, cx);
            }
            set_input_val(&ssh_port_in, "22", window, cx);
        }

        set_input_val(
            &aws_prof_in,
            info.aws.profile.clone().unwrap_or_else(|| "default".into()),
            window,
            cx,
        );
        set_input_val(
            &aws_reg_in,
            info.aws.region.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(
            &v_host_in,
            info.vault.host.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(&v_port_in, info.vault.port.to_string(), window, cx);
        set_input_val(
            &v_oidc_in,
            info.vault
                .oidc_mount
                .clone()
                .unwrap_or_else(|| "oidc".into()),
            window,
            cx,
        );
        set_input_val(
            &v_mount_in,
            info.vault
                .mount_path
                .clone()
                .unwrap_or_else(|| "databases_credentials".into()),
            window,
            cx,
        );
        set_input_val(
            &v_role_in,
            info.vault.role.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(
            &ssl_key_in,
            info.ssl.client_key_path.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(
            &ssl_cert_in,
            info.ssl.client_cert_path.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_input_val(
            &ssl_ca_in,
            info.ssl.ca_cert_path.clone().unwrap_or_default(),
            window,
            cx,
        );

        if let TimeZoneMode::Fixed(id) = &info.timezone {
            set_input_val(&tz_in, id.clone(), window, cx);
        } else {
            set_input_val(&tz_in, "UTC", window, cx);
        }

        self.active_tab_mut().draft.mark_clean(cx);
        refresh_draft_placeholders(&self.active_tab().draft, window, cx);
        cx.notify();
    }

    pub(crate) fn quick_connect_blank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let blank = ConnectionInfo::mysql_local();
        self.load_favorite(&blank, window, cx);
        let d = &mut self.active_tab_mut().draft;
        d.selected_favorite = None;
        d.selected_group = None;
        d.had_database_password = false;
        d.had_ssh_password = false;
        let name_in = d.inputs.name.clone();
        set_input_val(&name_in, "", window, cx);
        self.active_tab_mut().draft.mark_clean(cx);
        cx.notify();
    }

    pub(crate) fn open_favorites_plist_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal = Some(ModalState::FavoritesPlist {
            path: new_input(
                window,
                cx,
                expand_home("~/Documents/AceFavorites.plist"),
                "~/Documents/AceFavorites.plist",
                false,
            ),
            status: None,
        });
        cx.notify();
    }

    pub(crate) fn commit_export_plist(&mut self, cx: &mut Context<Self>) {
        let path_str = match &self.modal {
            Some(ModalState::FavoritesPlist { path, .. }) => expand_home(&read_input_val(path, cx)),
            _ => return,
        };
        let msg = match export_favorites_plist(&self.favorites, std::path::Path::new(&path_str)) {
            Ok(()) => tf(Msg::ExportedFavoritesTo, &[("path", &path_str)]),
            Err(e) => tf(Msg::ExportFailed, &[("error", &e.to_string())]),
        };
        if let Some(ModalState::FavoritesPlist { status, .. }) = self.modal.as_mut() {
            *status = Some(msg);
        }
        cx.notify();
    }

    pub(crate) fn commit_import_plist(&mut self, cx: &mut Context<Self>) {
        let path_str = match &self.modal {
            Some(ModalState::FavoritesPlist { path, .. }) => expand_home(&read_input_val(path, cx)),
            _ => return,
        };
        let msg = match import_favorites_plist(std::path::Path::new(&path_str)) {
            Ok(tree) => {
                let count = tree.all_connections().len();
                let mut next = self.favorites.clone();
                next.roots.extend(tree.roots);
                if !self.persist_tree(next, cx) {
                    return;
                }
                self.ungrouped_closed = false;
                tf(
                    Msg::ImportedConnectionsFrom,
                    &[("count", &count.to_string()), ("path", &path_str)],
                )
            }
            Err(e) => tf(Msg::ImportFailed, &[("error", &e.to_string())]),
        };
        if let Some(ModalState::FavoritesPlist { status, .. }) = self.modal.as_mut() {
            *status = Some(msg);
        }
        cx.notify();
    }
}
