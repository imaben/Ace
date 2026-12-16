//! Sync compare/apply engine and DDL export actions.

use super::messages::sync_error;
use super::types::{
    close_plan_in_background, same_endpoint, DataPolicy, EndpointFingerprint, Site,
    SyncConfirmState, SyncScope, SyncState,
};
use crate::gui::ddl_form::SelectOption;
use crate::gui::root::{create_draft, new_input, new_select, AceApp};
use crate::gui::runtime::{default_export_dir, tokio_rt};
use crate::gui::state::{ModalState, WorkspaceTab};
use crate::i18n::{t, t_str, Msg};
use ace_core::AceError;
use ace_driver::{CancelToken, ObjectKind};
use ace_sync::{Commit, Error as SyncError, Mode, Pair, Plan};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::IndexPath;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(in crate::gui) fn open_sync(
        &mut self,
        table: Option<String>,
        scope: SyncScope,
        data_policy: DataPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let source = Site::from_session(s);
        let tables: Vec<(String, bool)> = s
            .current_objects()
            .iter()
            .filter(|o| o.kind == ObjectKind::Table)
            .map(|o| (o.name.clone(), table.as_ref() == Some(&o.name)))
            .collect();

        let all_sites = self.collect_sync_sites();
        let mut sources = all_sites.clone();
        if !sources.iter().any(|x| same_endpoint(x, &source)) {
            sources.insert(0, source.clone());
        }
        let targets: Vec<Site> = all_sites
            .into_iter()
            .filter(|x| x.info.engine == source.info.engine && !same_endpoint(x, &source))
            .collect();
        let initial_target = if targets.len() == 1 {
            Some(targets[0].clone())
        } else {
            None
        };

        let source_opts: Vec<SelectOption> = sources
            .iter()
            .map(|site| SelectOption::new(site.key.clone(), site.label.clone()))
            .collect();
        let target_opts: Vec<SelectOption> = targets
            .iter()
            .map(|site| SelectOption::new(site.key.clone(), site.label.clone()))
            .collect();

        let source_select = new_select(window, cx, source_opts, Some(&source.key), true);
        let target_select = cx.new(|cx| {
            let ix = initial_target.as_ref().and_then(|t_site| {
                targets
                    .iter()
                    .position(|x| x.key == t_site.key)
                    .map(IndexPath::new)
            });
            SelectState::new(SearchableVec::new(target_opts), ix, window, cx).searchable(true)
        });
        let table_filter = new_input(window, cx, "", t(Msg::FilterTables), false);

        let tab_id = Uuid::new_v4();
        let mut subs = Vec::new();
        subs.push(
            cx.subscribe_in(&table_filter, window, |_this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subs.push(cx.subscribe_in(
            &source_select,
            window,
            move |this, _, ev: &SelectEvent<SearchableVec<SelectOption>>, window, cx| {
                if let SelectEvent::Confirm(Some(key)) = ev {
                    this.select_sync_source(tab_id, key.as_ref(), window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &target_select,
            window,
            move |this, _, ev: &SelectEvent<SearchableVec<SelectOption>>, _, cx| {
                if let SelectEvent::Confirm(Some(key)) = ev {
                    this.select_sync_target(tab_id, key.as_ref(), cx);
                }
            },
        ));

        let fingerprint = EndpointFingerprint {
            sources: sources
                .iter()
                .map(|x| (x.key.clone(), x.label.clone()))
                .collect(),
            targets: targets
                .iter()
                .map(|x| (x.key.clone(), x.label.clone()))
                .collect(),
            source_key: source.key.clone(),
            target_key: initial_target.as_ref().map(|x| x.key.clone()),
        };

        let sync_state = SyncState {
            source,
            target: initial_target,
            sources,
            targets,
            source_select,
            target_select,
            endpoint_fingerprint: fingerprint,
            scope,
            data_policy,
            use_transaction: false,
            tables,
            loading_tables: false,
            table_filter,
            only_diffs: false,
            active_table: None,
            plan: None,
            status: String::new(),
            status_is_error: false,
            running: None,
            running_apply: false,
            _subscriptions: subs,
        };

        let draft = create_draft(window, cx);
        self.tabs.push(WorkspaceTab {
            id: tab_id,
            draft,
            session: None,
            sync: Some(Box::new(sync_state)),
        });
        self.active_tab = self.tabs.len() - 1;
        cx.notify();
    }

    pub(crate) fn request_sync_apply_confirm(&mut self, tab_id: Uuid, cx: &mut Context<Self>) {
        let Some(sync) = self.sync_by_tab(tab_id) else {
            return;
        };
        if sync.running.is_some() {
            return;
        }
        let Some(target) = sync.target.as_ref() else {
            return;
        };
        let Some(plan) = sync.plan.as_ref() else {
            return;
        };
        if !plan.pending() {
            return;
        }
        let mode = plan.mode();
        let mut table_count = 0usize;
        let mut ddl_count = 0usize;
        let mut insert_rows = 0u64;
        let mut update_rows = 0u64;
        let mut skipped_count = 0usize;

        for t in plan.tables() {
            if t.blocked.is_some() {
                skipped_count += 1;
                continue;
            }
            if t.pending(mode) {
                table_count += 1;
                ddl_count += t.selected_count();
                if let Some(c) = &t.counts {
                    insert_rows += c.insert;
                    if mode == Mode::Merge {
                        update_rows += c.update;
                    }
                }
            }
        }

        self.modal = Some(ModalState::ConfirmSyncApply(Box::new(SyncConfirmState {
            tab_id,
            engine_name: sync.source.info.engine.display_name().to_string(),
            source_label: sync.source.label.clone(),
            target_label: target.label.clone(),
            mode,
            table_count,
            ddl_count,
            insert_rows,
            update_rows,
            skipped_count,
        })));
        cx.notify();
    }

    pub(crate) fn start_sync(
        &mut self,
        tab_id: Uuid,
        apply: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_sync_endpoints_if_needed(tab_id, window, cx);
        let Some(sync) = self.sync_by_tab_mut(tab_id) else {
            return;
        };
        if sync.running.is_some() {
            return;
        }
        let Some(target) = sync.target.clone() else {
            return;
        };
        let source = sync.source.clone();
        let names: Vec<_> = sync
            .tables
            .iter()
            .filter(|(_, b)| *b)
            .map(|(n, _)| n.clone())
            .collect();
        if names.is_empty() {
            return;
        }

        let plan = if apply {
            let taken = sync.plan.take();
            if taken.is_none() {
                return;
            }
            taken
        } else {
            close_plan_in_background(sync.plan.take());
            None
        };

        let mode = if apply {
            plan.as_ref()
                .map(Plan::mode)
                .unwrap_or_else(|| sync.initial_compare_mode())
        } else {
            sync.initial_compare_mode()
        };
        let combined = sync.scope == SyncScope::StructureAndData;
        let data_mode = sync.data_policy.to_mode();
        let commit = if sync.use_transaction {
            Commit::Table
        } else {
            Commit::Batch
        };

        let cancel = CancelToken::new();
        sync.running = Some(cancel.clone());
        sync.running_apply = apply;
        sync.status = t_str(Msg::SyncConnecting).to_string();
        sync.status_is_error = false;
        let target_for_refresh = target.clone();
        let target_schema = target.schema.clone();
        cx.notify();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio_rt().spawn(async move {
            let report = |msg| {
                let _ = tx.send(msg);
            };
            let pair = if let Some(plan) = plan {
                let pair = plan.pair();
                if apply {
                    if let Err(err) = plan.apply(commit, &cancel, report).await {
                        pair.close().await;
                        return Err(err);
                    }
                }
                pair
            } else {
                let src = source.open().await?;
                let dst = match target.open().await {
                    Ok(dst) => dst,
                    Err(err) => {
                        let _ = src.connection.close().await;
                        return Err(err.into());
                    }
                };
                match Pair::new(src.clone(), dst.clone()).await {
                    Ok(pair) => pair,
                    Err(err) => {
                        let _ = tokio::join!(src.connection.close(), dst.connection.close());
                        return Err(err);
                    }
                }
            };
            let mut next = match pair.compare(&names, mode, &cancel, report).await {
                Ok(plan) => plan,
                Err(err) => {
                    pair.close().await;
                    return Err(err);
                }
            };
            if combined
                && mode == Mode::Structure
                && !next.pending()
                && next.tables().iter().all(|t| t.blocked.is_none())
            {
                next = match pair.compare(&names, data_mode, &cancel, report).await {
                    Ok(plan) => plan,
                    Err(err) => {
                        pair.close().await;
                        return Err(err);
                    }
                };
            }
            let objects = if apply {
                pair.target_objects().await.ok()
            } else {
                None
            };
            Ok::<_, SyncError>((next, objects))
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Some(line) = rx.recv().await {
                this.update_in(cx, |app, _, cx| {
                    if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                        sync.status = line;
                        cx.notify();
                    }
                })
                .ok();
            }
            let result = task
                .await
                .unwrap_or_else(|e| Err(AceError::msg(e.to_string()).into()));
            this.update_in(cx, |app, _, cx| {
                let Some(sync) = app.sync_by_tab_mut(tab_id) else {
                    return;
                };
                sync.running = None;
                sync.running_apply = false;
                match result {
                    Ok((plan, objects)) => {
                        sync.status = if plan.mode() != mode {
                            t_str(Msg::SyncReviewDataComparison)
                        } else if apply {
                            t_str(Msg::SyncRechecked)
                        } else {
                            t_str(Msg::SyncComparedNoWrites)
                        }
                        .to_string();
                        sync.status_is_error = false;
                        // Keep currently inspected table if still present; otherwise auto-open first table with diffs when only 1 table was compared.
                        let keep_active = sync
                            .active_table
                            .as_ref()
                            .is_some_and(|name| plan.tables().iter().any(|t| &t.name == name));
                        if !keep_active {
                            if plan.tables().len() == 1 {
                                sync.active_table = Some(plan.tables()[0].name.clone());
                            } else {
                                sync.active_table = None;
                            }
                        }
                        sync.plan = Some(plan);
                        if let Some(objects) = objects {
                            for dst in app.tabs.iter_mut().filter_map(|t| t.session.as_mut()) {
                                let dst_site = Site::from_session(dst);
                                let matches_endpoint = same_endpoint(&dst_site, &target_for_refresh)
                                    || (dst.info.engine.is_postgres_family()
                                        && dst.info.engine == target_for_refresh.info.engine
                                        && dst.info.host.eq_ignore_ascii_case(&target_for_refresh.info.host)
                                        && dst.info.port == target_for_refresh.info.port
                                        && dst.current_db
                                            == target_for_refresh
                                                .info
                                                .database
                                                .as_deref()
                                                .unwrap_or(""));
                                if matches_endpoint {
                                    dst.replace_schema_objects(&target_schema, objects.clone());
                                    dst.schema_catalog
                                        .set_schema_tables(&target_schema, &objects);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        sync.status_is_error = true;
                        let stopped = if apply {
                            t_str(Msg::SyncApplyStopped)
                        } else {
                            t_str(Msg::SyncCompareStopped)
                        };
                        sync.status = if e.is_cancelled() {
                            stopped.to_string()
                        } else {
                            format!("{stopped} · {}", sync_error(&e))
                        };
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn stop_sync(&mut self, tab_id: Uuid, cx: &mut Context<Self>) {
        if let Some(sync) = self.sync_by_tab(tab_id) {
            if let Some(cancel) = &sync.running {
                cancel.cancel();
                cx.notify();
            }
        }
    }

    pub(crate) fn save_sync_ddl(&mut self, tab_id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sql) = self
            .sync_by_tab(tab_id)
            .and_then(|s| s.plan.as_ref())
            .map(Plan::sql)
            .filter(|sql| !sql.is_empty())
        else {
            return;
        };
        let pick = cx.prompt_for_new_path(&default_export_dir(), Some("sync.sql"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let result = tokio_rt()
                .spawn(async move { tokio::fs::write(path, sql).await })
                .await;
            this.update_in(cx, |app, _, cx| {
                if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                    match result {
                        Ok(Ok(())) => {
                            sync.status = t_str(Msg::SyncSqlExported).to_string();
                            sync.status_is_error = false;
                        }
                        Ok(Err(e)) => {
                            sync.status = e.to_string();
                            sync.status_is_error = true;
                        }
                        Err(e) => {
                            sync.status = e.to_string();
                            sync.status_is_error = true;
                        }
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn copy_table_sync_sql(&mut self, tab_id: Uuid, table_name: &str, cx: &mut Context<Self>) {
        let Some(sql) = self.sync_by_tab(tab_id).and_then(|s| {
            let plan = s.plan.as_ref()?;
            let tp = plan.tables().iter().find(|t| t.name == table_name)?;
            let lines: Vec<String> = tp
                .ddl
                .iter()
                .enumerate()
                .filter(|(i, _)| tp.selected(*i))
                .map(|(_, line)| format!("{line};"))
                .collect();
            if lines.is_empty() {
                None
            } else {
                Some(lines.join("\n"))
            }
        }) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(sql));
        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            sync.status = t_str(Msg::SyncSqlCopied).to_string();
            sync.status_is_error = false;
            cx.notify();
        }
    }
}
