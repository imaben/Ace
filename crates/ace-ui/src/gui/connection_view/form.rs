//! Connection form with a shared vertical anchor and content-sized tab bodies.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::favorites::NameAction;
use crate::gui::loading::{loading_bar, loading_spinner};
use crate::gui::root::AceApp;
use crate::gui::state::ConnectionFormTab;
use crate::gui::theme::Palette;
use crate::i18n::{connection_method_label, localize_form_error, t, t_str, timezone_label, Msg};
use ace_core::{
    favorite_color_count, favorite_color_rgb, ConnectionMethod, EngineKind, TimeZoneMode,
};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const LABEL_WIDTH: f32 = 88.0;
const CARD_WIDTH: f32 = 560.0;
// Reference height of the header and six-row form, including outer padding.
const FORM_SPACE: f32 = 500.0;

impl AceApp {
    pub(crate) fn render_connection_form(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = &self.active_tab().draft;
        let engine = draft.engine;
        let method = draft.method;
        let form_tab = if draft.form_tab.is_supported(engine) {
            draft.form_tab
        } else {
            ConnectionFormTab::General
        };
        let color_index = draft.color_index;
        let use_ssl = draft.use_ssl;
        let verify_ssl = draft.verify_server_cert;
        let rsa = draft.request_rsa_key;
        let compression = draft.use_compression;
        let local_infile = draft.allow_data_local_infile;
        let cleartext = draft.enable_cleartext_plugin;
        let connecting = draft.connecting;
        let testing = draft.testing;
        let form_error = draft.form_error.clone();
        let test_status = draft.test_status.clone();
        let tz = draft.timezone.clone();
        let is_selected_fav = draft.selected_favorite.is_some();
        let changed = draft.changed(cx);
        let heading = if is_selected_fav && !draft.new_connection {
            Msg::EditSavedConnection
        } else {
            Msg::NewConnection
        };
        let hint = if draft.stale {
            Some(Msg::FavStale)
        } else if changed {
            Some(Msg::FavUnsaved)
        } else if !is_selected_fav && !draft.new_connection {
            Some(Msg::EnterConnectionDetails)
        } else {
            None
        };

        let is_sqlite = engine == EngineKind::Sqlite;
        let is_oracle = engine == EngineKind::Oracle;
        let is_ssh = method == ConnectionMethod::SshTunnel;
        let supports_ssh = ConnectionFormTab::supports_ssh(engine);
        let supports_advanced = ConnectionFormTab::supports_advanced(engine);
        let ssl_forced = method == ConnectionMethod::AwsIam;
        let effective_ssl = use_ssl || ssl_forced;
        let shows_ssl_files = supports_advanced && !ssl_forced && use_ssl;
        let has_advanced_overrides = supports_advanced
            && (effective_ssl
                || rsa
                || local_infile
                || cleartext
                || !compression
                || !matches!(tz, TimeZoneMode::Server));

        let database_label = if is_oracle {
            Msg::OracleServiceName
        } else {
            Msg::Database
        };

        let tz_label = timezone_label(&tz);
        let is_fixed_tz = matches!(tz, TimeZoneMode::Fixed(_));

        // Build active sub-tab body content.
        let tab_body: AnyElement = match form_tab {
            ConnectionFormTab::General => {
                if is_sqlite {
                    v_flex()
                        .w_full()
                        .gap(px(12.))
                        .child(form_row(
                            t_str(Msg::DatabaseFile),
                            Input::new(&draft.inputs.database).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(
                            h_flex()
                                .w_full()
                                .pl(px(LABEL_WIDTH + 10.))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap(px(10.))
                                        .p(px(12.))
                                        .items_start()
                                        .rounded(px(8.))
                                        .bg(p.surface_subtle)
                                        .border_1()
                                        .border_color(p.hairline)
                                        .child(
                                            div().pt(px(2.)).flex_shrink_0().child(
                                                Icon::new(Lucide::Database)
                                                    .size(px(14.))
                                                    .text_color(p.text_muted),
                                            ),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(4.))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(p.text_secondary)
                                                        .child(t(Msg::SqliteFileHintTitle)),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.text_muted)
                                                        .child(t(Msg::SqliteFileHintBody)),
                                                ),
                                        ),
                                ),
                        )
                        .into_any_element()
                } else {
                    // Connection methods shown in General (SSH Tunnel has its own dedicated tab).
                    let general_methods: Vec<ConnectionMethod> =
                        ConnectionMethod::for_engine(engine)
                            .iter()
                            .copied()
                            .filter(|m| *m != ConnectionMethod::SshTunnel)
                            .collect();

                    let method_control: AnyElement = if general_methods.len() > 1 {
                        h_flex()
                            .flex_1()
                            .p(px(2.))
                            .gap(px(2.))
                            .rounded(px(7.))
                            .bg(p.surface_subtle)
                            .children(general_methods.into_iter().map(|m_val| {
                                let active = if m_val == ConnectionMethod::Tcp {
                                    matches!(
                                        method,
                                        ConnectionMethod::Tcp | ConnectionMethod::SshTunnel
                                    )
                                } else {
                                    method == m_val
                                };
                                div()
                                    .id(SharedString::from(format!("meth-{}", m_val.label())))
                                    .flex_1()
                                    .h(px(24.))
                                    .rounded(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .when(active, |b| {
                                        b.bg(p.window_bg)
                                            .text_color(p.text)
                                            .font_weight(FontWeight::MEDIUM)
                                            .border_1()
                                            .border_color(p.border)
                                    })
                                    .when(!active, |b| {
                                        b.text_color(p.text_muted)
                                            .hover(|h| h.text_color(p.text))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let d = &mut this.active_tab_mut().draft;
                                        if m_val == ConnectionMethod::Tcp
                                            && d.method == ConnectionMethod::SshTunnel
                                        {
                                            // Keep SSH enabled when clicking TCP/IP; toggle SSH in the SSH tab.
                                        } else {
                                            d.method = m_val;
                                            if m_val == ConnectionMethod::AwsIam {
                                                d.use_ssl = true;
                                            }
                                        }
                                        d.form_error = None;
                                        cx.notify();
                                    }))
                                    .child(connection_method_label(m_val))
                            }))
                            .into_any_element()
                    } else {
                        let only = general_methods
                            .first()
                            .copied()
                            .unwrap_or(ConnectionMethod::Tcp);
                        h_flex()
                            .h(px(26.))
                            .px(px(10.))
                            .items_center()
                            .rounded(px(6.))
                            .bg(p.surface_subtle)
                            .border_1()
                            .border_color(p.hairline)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(connection_method_label(only))
                            .into_any_element()
                    };

                    let method_row = form_row(
                        t_str(Msg::ConnectionMethod),
                        h_flex()
                            .w_full()
                            .gap(px(6.))
                            .items_center()
                            .child(method_control)
                            .when(is_ssh, |row| {
                                row.child(
                                    h_flex()
                                        .id("badge-ssh-active")
                                        .h(px(26.))
                                        .px(px(8.))
                                        .gap(px(4.))
                                        .flex_shrink_0()
                                        .items_center()
                                        .rounded(px(6.))
                                        .bg(p.accent_subtle)
                                        .border_1()
                                        .border_color(p.accent)
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.accent)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.active_tab_mut().draft.form_tab =
                                                ConnectionFormTab::Ssh;
                                            cx.notify();
                                        }))
                                        .child(t(Msg::SshTunnelActiveBadge)),
                                )
                            }),
                        p,
                    );

                    let mut fields: Vec<AnyElement> = vec![method_row];

                    match method {
                        ConnectionMethod::Tcp | ConnectionMethod::SshTunnel => {
                            let host_label = if is_ssh && !is_oracle {
                                Msg::MysqlHost
                            } else {
                                Msg::Host
                            };
                            fields.push(form_host_port_row(
                                t_str(host_label),
                                Input::new(&draft.inputs.host).with_size(CONTROL_SIZE),
                                t_str(Msg::Port),
                                Input::new(&draft.inputs.port).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Username),
                                Input::new(&draft.inputs.user).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Password),
                                Input::new(&draft.inputs.password)
                                    .with_size(CONTROL_SIZE)
                                    .mask_toggle(),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(database_label),
                                Input::new(&draft.inputs.database).with_size(CONTROL_SIZE),
                                p,
                            ));
                        }
                        ConnectionMethod::Socket => {
                            fields.push(form_row(
                                t_str(Msg::Socket),
                                Input::new(&draft.inputs.socket).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Username),
                                Input::new(&draft.inputs.user).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Password),
                                Input::new(&draft.inputs.password)
                                    .with_size(CONTROL_SIZE)
                                    .mask_toggle(),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Database),
                                Input::new(&draft.inputs.database).with_size(CONTROL_SIZE),
                                p,
                            ));
                        }
                        ConnectionMethod::AwsIam => {
                            fields.push(form_host_port_row(
                                t_str(Msg::Host),
                                Input::new(&draft.inputs.host).with_size(CONTROL_SIZE),
                                t_str(Msg::Port),
                                Input::new(&draft.inputs.port).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Username),
                                Input::new(&draft.inputs.user).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Database),
                                Input::new(&draft.inputs.database).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_split_row(
                                t_str(Msg::AwsProfile),
                                Input::new(&draft.inputs.aws_profile).with_size(CONTROL_SIZE),
                                t_str(Msg::Region),
                                Input::new(&draft.inputs.aws_region).with_size(CONTROL_SIZE),
                                p,
                            ));
                        }
                        ConnectionMethod::Vault => {
                            fields.push(form_host_port_row(
                                t_str(Msg::Host),
                                Input::new(&draft.inputs.host).with_size(CONTROL_SIZE),
                                t_str(Msg::Port),
                                Input::new(&draft.inputs.port).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Database),
                                Input::new(&draft.inputs.database).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_host_port_row(
                                t_str(Msg::VaultHost),
                                Input::new(&draft.inputs.vault_host).with_size(CONTROL_SIZE),
                                t_str(Msg::VaultPort),
                                Input::new(&draft.inputs.vault_port).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_split_row(
                                t_str(Msg::OidcMount),
                                Input::new(&draft.inputs.vault_oidc).with_size(CONTROL_SIZE),
                                t_str(Msg::VaultMount),
                                Input::new(&draft.inputs.vault_mount).with_size(CONTROL_SIZE),
                                p,
                            ));
                            fields.push(form_row(
                                t_str(Msg::Role),
                                Input::new(&draft.inputs.vault_role).with_size(CONTROL_SIZE),
                                p,
                            ));
                        }
                    }

                    v_flex().w_full().gap(px(8.)).children(fields).into_any_element()
                }
            }
            ConnectionFormTab::Ssh => {
                let ssh_disabled = !is_ssh;
                let mut ssh_fields: Vec<AnyElement> = vec![
                    form_host_port_row(
                        t_str(Msg::SshHost),
                        Input::new(&draft.inputs.ssh_host)
                            .with_size(CONTROL_SIZE)
                            .disabled(ssh_disabled),
                        t_str(Msg::SshPort),
                        Input::new(&draft.inputs.ssh_port)
                            .with_size(CONTROL_SIZE)
                            .disabled(ssh_disabled),
                        p,
                    ),
                    form_row(
                        t_str(Msg::SshUser),
                        Input::new(&draft.inputs.ssh_user)
                            .with_size(CONTROL_SIZE)
                            .disabled(ssh_disabled),
                        p,
                    ),
                    form_row(
                        t_str(Msg::SshPassword),
                        Input::new(&draft.inputs.ssh_password)
                            .with_size(CONTROL_SIZE)
                            .mask_toggle()
                            .disabled(ssh_disabled),
                        p,
                    ),
                    form_row(
                        t_str(Msg::SshKey),
                        Input::new(&draft.inputs.ssh_key)
                            .with_size(CONTROL_SIZE)
                            .disabled(ssh_disabled),
                        p,
                    ),
                ];
                if !is_oracle {
                    ssh_fields.push(form_row(
                        t_str(Msg::RemoteSocket),
                        Input::new(&draft.inputs.ssh_remote_socket)
                            .with_size(CONTROL_SIZE)
                            .disabled(ssh_disabled),
                        p,
                    ));
                }

                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(26.))
                            .pl(px(LABEL_WIDTH + 10.))
                            .items_center()
                            .child(
                                Checkbox::new("opt-use-ssh")
                                    .with_size(CONTROL_SIZE)
                                    .label(t(Msg::UseSshTunnel))
                                    .checked(is_ssh)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        let d = &mut this.active_tab_mut().draft;
                                        d.method = if *checked {
                                            ConnectionMethod::SshTunnel
                                        } else {
                                            ConnectionMethod::Tcp
                                        };
                                        d.form_error = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .when(ssh_disabled, |el| el.opacity(0.55))
                            .children(ssh_fields),
                    )
                    .into_any_element()
            }
            ConnectionFormTab::Advanced => v_flex()
                .w_full()
                .gap(px(8.))
                .child(form_row(
                    t_str(Msg::TimeZone),
                    h_flex()
                        .w_full()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            h_flex()
                                .id("tz-mode")
                                .flex_1()
                                .h(px(28.))
                                .px(px(10.))
                                .items_center()
                                .justify_between()
                                .rounded(px(6.))
                                .bg(p.window_bg)
                                .border_1()
                                .border_color(p.border)
                                .cursor_pointer()
                                .hover(|h| h.bg(p.hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let d = &mut this.active_tab_mut().draft;
                                    d.timezone = match &d.timezone {
                                        TimeZoneMode::Server => TimeZoneMode::System,
                                        TimeZoneMode::System => TimeZoneMode::Fixed("UTC".into()),
                                        TimeZoneMode::Fixed(_) => TimeZoneMode::Server,
                                    };
                                    cx.notify();
                                }))
                                .child(div().text_xs().text_color(p.text).child(tz_label))
                                .child(
                                    Icon::new(Lucide::ChevronsUpDown)
                                        .size(px(12.))
                                        .text_color(p.text_muted),
                                ),
                        )
                        .when(is_fixed_tz, |row| {
                            row.child(
                                div().w(px(110.)).child(
                                    Input::new(&draft.inputs.timezone_fixed)
                                        .with_size(CONTROL_SIZE),
                                ),
                            )
                        }),
                    p,
                ))
                .child(
                    v_flex()
                        .w_full()
                        .pl(px(LABEL_WIDTH + 10.))
                        .pt(px(2.))
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .child(
                                    div().w(px(196.)).flex_shrink_0().child(
                                        Checkbox::new("opt-ssl")
                                            .with_size(CONTROL_SIZE)
                                            .label(t(Msg::RequireSsl))
                                            .checked(effective_ssl)
                                            .disabled(ssl_forced)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.active_tab_mut().draft.use_ssl = *checked;
                                                cx.notify();
                                            })),
                                    ),
                                )
                                .child(
                                    div().flex_1().child(
                                        Checkbox::new("opt-rsa")
                                            .with_size(CONTROL_SIZE)
                                            .label(t(Msg::GetPublicKey))
                                            .checked(rsa)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.active_tab_mut().draft.request_rsa_key =
                                                    *checked;
                                                cx.notify();
                                            })),
                                    ),
                                ),
                        )
                        .when(effective_ssl && !ssl_forced, |col| {
                            col.child(
                                h_flex().w_full().items_center().child(
                                    div().w(px(196.)).flex_shrink_0().child(
                                        Checkbox::new("opt-ssl-verify")
                                            .with_size(CONTROL_SIZE)
                                            .label(t(Msg::VerifyServerCert))
                                            .checked(verify_ssl)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.active_tab_mut().draft.verify_server_cert =
                                                    *checked;
                                                cx.notify();
                                            })),
                                    ),
                                ),
                            )
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .child(
                                    div().w(px(196.)).flex_shrink_0().child(
                                        Checkbox::new("opt-compress")
                                            .with_size(CONTROL_SIZE)
                                            .label(t(Msg::UseCompression))
                                            .checked(compression)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.active_tab_mut().draft.use_compression =
                                                    *checked;
                                                cx.notify();
                                            })),
                                    ),
                                )
                                .child(
                                    div().flex_1().child(
                                        Checkbox::new("opt-local-infile")
                                            .with_size(CONTROL_SIZE)
                                            .label(t(Msg::LocalDataInfile))
                                            .checked(local_infile)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.active_tab_mut()
                                                    .draft
                                                    .allow_data_local_infile = *checked;
                                                cx.notify();
                                            })),
                                    ),
                                ),
                        )
                        .child(
                            h_flex().w_full().items_center().child(
                                Checkbox::new("opt-cleartext")
                                    .with_size(CONTROL_SIZE)
                                    .label(t(Msg::EnableCleartextPlugin))
                                    .checked(cleartext)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.active_tab_mut().draft.enable_cleartext_plugin =
                                            *checked;
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .when(shows_ssl_files, |col| {
                    col.child(
                        v_flex()
                            .w_full()
                            .pt(px(4.))
                            .gap(px(6.))
                            .child(form_row(
                                t_str(Msg::CaCert),
                                Input::new(&draft.inputs.ssl_ca).with_size(CONTROL_SIZE),
                                p,
                            ))
                            .child(form_row(
                                t_str(Msg::Certificate),
                                Input::new(&draft.inputs.ssl_cert).with_size(CONTROL_SIZE),
                                p,
                            ))
                            .child(form_row(
                                t_str(Msg::KeyFile),
                                Input::new(&draft.inputs.ssl_key).with_size(CONTROL_SIZE),
                                p,
                            )),
                    )
                })
                .into_any_element(),
        };

        // Split spare height evenly above and below the reference form. Keep the
        // spacer outside the scroll area so short tabs only scroll when needed.
        v_flex()
            .size_full()
            .bg(p.window_bg)
            .child(div().flex_1())
            .child(
                v_flex()
                    .w_full()
                    .flex_grow(1.)
                    .flex_basis(px(FORM_SPACE))
                    .py(px(8.))
                    .px(px(24.))
                    .items_center()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w(px(CARD_WIDTH))
                            .max_w_full()
                            .gap(px(8.))
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap(px(8.))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(px(8.))
                                            .items_center()
                                            .child(
                                                Icon::new(Lucide::Database)
                                                    .size(px(18.))
                                                    .text_color(p.accent),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child(t(heading)),
                                            )
                                            .when_some(hint, |row, msg| {
                                                row.child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_right()
                                                        .text_xs()
                                                        .text_color(p.text_muted)
                                                        .child(t(msg)),
                                                )
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .flex_wrap()
                                            .gap(px(2.))
                                            .p(px(2.))
                                            .rounded(px(6.))
                                            .bg(p.surface_subtle)
                                            .children(
                                                [
                                                    (EngineKind::Mysql, Msg::EngineMysql),
                                                    (EngineKind::MariaDb, Msg::EngineMariaDb),
                                                    (EngineKind::Postgres, Msg::EnginePostgres),
                                                    (EngineKind::Kingbase, Msg::EngineKingbase),
                                                    (EngineKind::Oracle, Msg::EngineOracle),
                                                    (EngineKind::Sqlite, Msg::EngineSqlite),
                                                ]
                                                .into_iter()
                                                .map(|(ek, msg)| {
                                                    let lbl = t_str(msg);
                                                    let active = engine == ek;
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "eng-{ek:?}"
                                                        )))
                                                        .flex_1()
                                                        .min_w(px(68.))
                                                        .h(px(28.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .rounded(px(4.))
                                                        .cursor_pointer()
                                                        .text_xs()
                                                        .when(active, |el| {
                                                            el.bg(p.card_bg)
                                                                .text_color(p.text)
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .shadow_xs()
                                                        })
                                                        .when(!active, |el| {
                                                            el.text_color(p.text_muted)
                                                                .hover(|h| h.text_color(p.text))
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.set_engine(ek, window, cx);
                                                            },
                                                        ))
                                                        .child(lbl)
                                                }),
                                            ),
                                    ),
                            )
                            // Main connection card
                            .child(
                                v_flex()
                                    .relative()
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .w_full()
                                    .rounded(px(10.))
                                    .bg(p.card_bg)
                                    .border_1()
                                    .border_color(p.border)
                                    .px(px(20.))
                                    .py(px(12.))
                                    .gap(px(8.))
                                    .when(connecting || testing, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .right_0()
                                                .child(loading_bar("conn-card-loading", p)),
                                        )
                                    })
                                    // Shared identity section: Name + Group on one row, Colour below
                                    .child(form_name_group_row(
                                        t_str(Msg::Name),
                                        Input::new(&draft.inputs.name).with_size(CONTROL_SIZE),
                                        t_str(Msg::ConnectionGroup),
                                        self.group_picker(cx),
                                        p,
                                    ))
                                    .child(form_row(
                                        t_str(Msg::Colour),
                                        h_flex()
                                            .h(px(26.))
                                            .gap(px(8.))
                                            .items_center()
                                            .child(color_swatch(
                                                "swatch-none",
                                                None,
                                                color_index < 0,
                                                true,
                                                p,
                                                cx.listener(|this, _, _, cx| {
                                                    this.active_tab_mut().draft.color_index = -1;
                                                    cx.notify();
                                                }),
                                            ))
                                            .children((0..favorite_color_count() as i32).map(
                                                |idx| {
                                                    color_swatch(
                                                        SharedString::from(format!("swatch-{idx}")),
                                                        favorite_color_rgb(idx),
                                                        color_index == idx,
                                                        false,
                                                        p,
                                                        cx.listener(move |this, _, _, cx| {
                                                            this.active_tab_mut()
                                                                .draft
                                                                .color_index = idx;
                                                            cx.notify();
                                                        }),
                                                    )
                                                },
                                            )),
                                        p,
                                    ))
                                    // Internal sub-tab bar (always 3 slots so frame geometry never shifts)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .mt(px(4.))
                                            .border_b_1()
                                            .border_color(p.hairline)
                                            .gap(px(16.))
                                            .child(section_tab(
                                                "conn-tab-general",
                                                t_str(Msg::ConnTabGeneral),
                                                form_tab == ConnectionFormTab::General,
                                                true,
                                                false,
                                                p,
                                                cx.listener(|this, _, _, cx| {
                                                    this.active_tab_mut().draft.form_tab =
                                                        ConnectionFormTab::General;
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(section_tab(
                                                "conn-tab-ssh",
                                                t_str(Msg::ConnTabSsh),
                                                form_tab == ConnectionFormTab::Ssh,
                                                supports_ssh,
                                                supports_ssh && is_ssh,
                                                p,
                                                cx.listener(move |this, _, _, cx| {
                                                    if supports_ssh {
                                                        this.active_tab_mut().draft.form_tab =
                                                            ConnectionFormTab::Ssh;
                                                        cx.notify();
                                                    }
                                                }),
                                            ))
                                            .child(section_tab(
                                                "conn-tab-advanced",
                                                t_str(Msg::ConnTabAdvanced),
                                                form_tab == ConnectionFormTab::Advanced,
                                                supports_advanced,
                                                has_advanced_overrides,
                                                p,
                                                cx.listener(move |this, _, _, cx| {
                                                    if supports_advanced {
                                                        this.active_tab_mut().draft.form_tab =
                                                            ConnectionFormTab::Advanced;
                                                        cx.notify();
                                                    }
                                                }),
                                            )),
                                    )
                                    // Active sub-tab body (natural height so there is no dead space before the action row)
                                    .child(
                                        div()
                                            .w_full()
                                            .pt(px(6.))
                                            .pb(px(2.))
                                            .child(tab_body),
                                    )
                                    // Error / Test status banner
                                    .when_some(form_error, |el, err| {
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .px(px(10.))
                                                .py(px(8.))
                                                .gap(px(8.))
                                                .items_start()
                                                .rounded(px(6.))
                                                .bg(p.danger_subtle)
                                                .border_1()
                                                .border_color(p.danger)
                                                .overflow_hidden()
                                                .child(
                                                    div().pt(px(1.)).flex_shrink_0().child(
                                                        Icon::new(Lucide::CircleAlert)
                                                            .size(px(14.))
                                                            .text_color(p.danger),
                                                    ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_xs()
                                                        .text_color(p.danger)
                                                        .child(localize_form_error(&err)),
                                                ),
                                        )
                                    })
                                    .when_some(test_status, |el, (ok, msg)| {
                                        let fg = if ok { p.success } else { p.danger };
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .px(px(10.))
                                                .py(px(7.))
                                                .gap(px(8.))
                                                .items_start()
                                                .rounded(px(6.))
                                                .bg(p.surface_subtle)
                                                .overflow_hidden()
                                                .child(
                                                    div().pt(px(1.)).flex_shrink_0().child(
                                                        Icon::new(if ok {
                                                            Lucide::CircleCheck
                                                        } else {
                                                            Lucide::CircleX
                                                        })
                                                        .size(px(14.))
                                                        .text_color(fg),
                                                    ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_xs()
                                                        .text_color(fg)
                                                        .child(msg),
                                                ),
                                        )
                                    })
                                    // Bottom Action Row
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .mt(px(4.))
                                            .flex_wrap()
                                            .pt(px(12.))
                                            .border_t_1()
                                            .border_color(p.hairline)
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                Button::new("btn-test-conn")
                                                    .outline()
                                                    .small()
                                                    .loading(testing)
                                                    .label(t(Msg::TestConnection))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.test_active_connection(window, cx);
                                                    })),
                                            )
                                            .child(
                                                Button::new("btn-save-fav")
                                                    .ghost()
                                                    .small()
                                                    .label(if is_selected_fav {
                                                        t_str(Msg::SaveChanges)
                                                    } else {
                                                        t_str(Msg::AddToFavorites)
                                                    })
                                                    .disabled(
                                                        connecting
                                                            || testing
                                                            || self.favorites_error
                                                            || draft.stale
                                                            || (is_selected_fav && !changed),
                                                    )
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.save_connection(None, window, cx);
                                                    })),
                                            )
                                            .when(is_selected_fav, |row| {
                                                row.child(
                                                    Button::new("fav-save-as")
                                                        .ghost()
                                                        .small()
                                                        .label(t(Msg::FavSaveAs))
                                                        .disabled(
                                                            connecting
                                                                || testing
                                                                || self.favorites_error,
                                                        )
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.name_dialog(
                                                                    NameAction::SaveAs,
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                )
                                            })
                                            .child(div().flex_1())
                                            .child(
                                                div()
                                                    .id("btn-connect-primary")
                                                    .h(px(30.))
                                                    .min_w(px(106.))
                                                    .px(px(16.))
                                                    .rounded(px(6.))
                                                    .bg(p.accent)
                                                    .hover(|h| h.bg(p.accent_hover))
                                                    .cursor_pointer()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap(px(6.))
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.accent_fg)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.connect_active_tab(window, cx);
                                                    }))
                                                    .when(connecting, |el| {
                                                        el.child(loading_spinner(
                                                            Size::XSmall,
                                                            p.accent_fg,
                                                        ))
                                                    })
                                                    .child(if connecting {
                                                        t_str(Msg::Connecting)
                                                    } else {
                                                        t_str(Msg::Connect)
                                                    }),
                                            ),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn section_tab(
    id: &'static str,
    label: &'static str,
    active: bool,
    enabled: bool,
    has_indicator: bool,
    p: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    h_flex()
        .id(id)
        .h(px(30.))
        .pb(px(4.))
        .gap(px(5.))
        .items_center()
        .border_b_2()
        .border_color(if active {
            p.accent
        } else {
            rgba(0x00000000)
        })
        .text_xs()
        .when(active, |el| {
            el.text_color(p.text).font_weight(FontWeight::MEDIUM)
        })
        .when(!active && enabled, |el| {
            el.text_color(p.text_muted)
                .cursor_pointer()
                .hover(|h| h.text_color(p.text))
        })
        .when(!enabled, |el| el.text_color(p.text_muted).opacity(0.4))
        .when(enabled, |el| el.on_click(on_click))
        .child(label)
        .when(has_indicator, |el| {
            el.child(div().size(px(6.)).rounded(px(3.)).bg(p.accent))
        })
        .into_any_element()
}

fn form_row(label: &'static str, field: impl IntoElement, p: Palette) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(28.))
        .gap(px(10.))
        .items_center()
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.text_secondary)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(field))
        .into_any_element()
}

fn form_host_port_row(
    host_label: &'static str,
    host_field: impl IntoElement,
    port_label: &'static str,
    port_field: impl IntoElement,
    p: Palette,
) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(28.))
        .gap(px(10.))
        .items_center()
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.text_secondary)
                .child(host_label),
        )
        .child(div().flex_1().min_w_0().child(host_field))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(p.text_secondary)
                .child(port_label),
        )
        .child(div().w(px(88.)).flex_shrink_0().child(port_field))
        .into_any_element()
}

fn form_name_group_row(
    name_label: &'static str,
    name_field: impl IntoElement,
    group_label: &'static str,
    group_field: impl IntoElement,
    p: Palette,
) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(28.))
        .gap(px(10.))
        .items_center()
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.text_secondary)
                .child(name_label),
        )
        .child(div().flex_1().min_w_0().child(name_field))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(p.text_secondary)
                .child(group_label),
        )
        .child(div().w(px(140.)).flex_shrink_0().child(group_field))
        .into_any_element()
}

fn form_split_row(
    left_label: &'static str,
    left_field: impl IntoElement,
    right_label: &'static str,
    right_field: impl IntoElement,
    p: Palette,
) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(28.))
        .gap(px(10.))
        .items_center()
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.text_secondary)
                .child(left_label),
        )
        .child(div().flex_1().min_w_0().child(left_field))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(p.text_secondary)
                .child(right_label),
        )
        .child(div().flex_1().min_w_0().child(right_field))
        .into_any_element()
}

pub(super) fn color_swatch(
    id: impl Into<SharedString>,
    rgb_opt: Option<(u8, u8, u8)>,
    selected: bool,
    none: bool,
    p: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let dot = if none {
        div()
            .size(px(15.))
            .rounded(px(8.))
            .border_1()
            .border_color(if selected { p.accent } else { p.text_muted })
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(7.)).h(px(1.5)).bg(p.text_muted))
    } else {
        let (r, g, b) = rgb_opt.unwrap_or((160, 160, 160));
        let hex = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        div()
            .size(px(15.))
            .rounded(px(8.))
            .bg(rgb(hex))
            .when(selected, |el| el.border_2().border_color(p.text))
            .when(!selected, |el| el.border_1().border_color(p.border))
    };

    div()
        .id(id.into())
        .p(px(2.))
        .rounded(px(10.))
        .cursor_pointer()
        .when(selected, |el| el.bg(p.accent_subtle))
        .on_click(on_click)
        .child(dot)
        .into_any_element()
}
