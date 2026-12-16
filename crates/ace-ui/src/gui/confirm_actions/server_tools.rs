//! Server tools modal actions.

use crate::gui::data_grid::{AceGridDelegate, GridCell};
use crate::gui::root::{new_input, read_input_val, AceApp};
use crate::gui::runtime::tokio_rt;
use crate::gui::state::{
    sorted_variables,
    ModalState, ServerToolsTab,
};
use crate::i18n::{t, t_str, Msg};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::*;

impl AceApp {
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
