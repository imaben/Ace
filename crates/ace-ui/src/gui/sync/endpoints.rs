//! Sync endpoint discovery, selection, and source table loading.

use super::types::{
    is_system_database, is_system_schema, same_endpoint, EndpointFingerprint, Site, SyncState,
};
use crate::gui::ddl_form::SelectOption;
use crate::gui::root::{replace_select_items, AceApp};
use crate::gui::runtime::tokio_rt;
use ace_core::{AceError, EngineKind};
use ace_driver::ObjectKind;
use gpui_kit::component::select::SearchableVec;
use gpui_kit::component::{IndexPath};
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn collect_sync_sites(&self) -> Vec<Site> {
        let mut sites: Vec<Site> = Vec::new();
        for tab in &self.tabs {
            if let Some(session) = &tab.session {
                let site = Site::from_session(session);
                if !sites.iter().any(|existing| same_endpoint(existing, &site)) {
                    sites.push(site);
                }
            }
        }
        for tab in &self.tabs {
            let Some(session) = &tab.session else {
                continue;
            };
            if session.info.engine == EngineKind::Sqlite {
                continue;
            }
            if session.info.engine.is_postgres_family() && !session.current_db.is_empty() {
                for schema in &session.schemas {
                    if schema.is_empty() || is_system_schema(schema) {
                        continue;
                    }
                    let candidate = Site::from_same_db_schema(session, schema);
                    if !sites
                        .iter()
                        .any(|existing| same_endpoint(existing, &candidate))
                    {
                        sites.push(candidate);
                    }
                }
            }
            for db in &session.databases {
                if db.is_empty() || is_system_database(session.info.engine, db) {
                    continue;
                }
                let candidate = Site::from_same_server_db(session, db);
                if !sites
                    .iter()
                    .any(|existing| same_endpoint(existing, &candidate))
                {
                    sites.push(candidate);
                }
            }
        }
        sites
    }

    pub(crate) fn sync_by_tab(&self, tab_id: Uuid) -> Option<&SyncState> {
        self.tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.sync.as_deref())
    }

    pub(crate) fn sync_by_tab_mut(&mut self, tab_id: Uuid) -> Option<&mut SyncState> {
        self.tabs
            .iter_mut()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.sync.as_deref_mut())
    }

    pub(crate) fn refresh_sync_endpoints_if_needed(
        &mut self,
        tab_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all_sites = self.collect_sync_sites();
        let Some(sync) = self.sync_by_tab(tab_id) else {
            return;
        };
        if sync.running.is_some() {
            return;
        }
        let current_source = sync.source.clone();
        let current_target = sync.target.clone();

        let mut sources = all_sites.clone();
        let resolved_source = sources
            .iter()
            .find(|x| x.key == current_source.key || same_endpoint(x, &current_source))
            .cloned()
            .unwrap_or_else(|| {
                sources.insert(0, current_source.clone());
                current_source.clone()
            });

        let mut targets: Vec<Site> = all_sites
            .into_iter()
            .filter(|x| {
                x.info.engine == resolved_source.info.engine && !same_endpoint(x, &resolved_source)
            })
            .collect();

        let resolved_target = current_target.clone().and_then(|t_site| {
            if t_site.info.engine != resolved_source.info.engine
                || same_endpoint(&t_site, &resolved_source)
            {
                return None;
            }
            if let Some(found) = targets
                .iter()
                .find(|x| x.key == t_site.key || same_endpoint(x, &t_site))
            {
                Some(found.clone())
            } else {
                targets.insert(0, t_site.clone());
                Some(t_site)
            }
        });

        let next_fp = EndpointFingerprint {
            sources: sources
                .iter()
                .map(|x| (x.key.clone(), x.label.clone()))
                .collect(),
            targets: targets
                .iter()
                .map(|x| (x.key.clone(), x.label.clone()))
                .collect(),
            source_key: resolved_source.key.clone(),
            target_key: resolved_target.as_ref().map(|x| x.key.clone()),
        };

        let source_changed = !same_endpoint(&current_source, &resolved_source);
        let target_changed = match (&current_target, &resolved_target) {
            (Some(current), Some(resolved)) => !same_endpoint(current, resolved),
            (None, None) => false,
            _ => true,
        };
        if next_fp == sync.endpoint_fingerprint && !source_changed && !target_changed {
            return;
        }

        let source_select = sync.source_select.clone();
        let target_select = sync.target_select.clone();
        let source_opts: Vec<SelectOption> = sources
            .iter()
            .map(|x| SelectOption::new(x.key.clone(), x.label.clone()))
            .collect();
        let target_opts: Vec<SelectOption> = targets
            .iter()
            .map(|x| SelectOption::new(x.key.clone(), x.label.clone()))
            .collect();
        let target_ix = resolved_target.as_ref().and_then(|t_site| {
            targets
                .iter()
                .position(|x| x.key == t_site.key)
                .map(IndexPath::new)
        });

        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            sync.source = resolved_source.clone();
            sync.target = resolved_target;
            sync.sources = sources;
            sync.targets = targets;
            sync.endpoint_fingerprint = next_fp;
            if source_changed || target_changed {
                sync.reset_plan();
            }
        }

        replace_select_items(
            &source_select,
            source_opts,
            Some(&resolved_source.key),
            window,
            cx,
        );
        target_select.update(cx, |sel, cx| {
            sel.set_items(SearchableVec::new(target_opts), window, cx);
            sel.set_selected_index(target_ix, window, cx);
        });
        if source_changed {
            self.load_tables_for_sync_source(tab_id, resolved_source, None, window, cx);
        }
    }

    pub(crate) fn select_sync_source(
        &mut self,
        tab_id: Uuid,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(new_source) = self.sync_by_tab(tab_id).and_then(|s| {
            if s.running.is_some() || s.source.key == key {
                return None;
            }
            s.sources.iter().find(|x| x.key == key).cloned()
        }) else {
            return;
        };
        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            sync.source = new_source.clone();
            if sync.target.as_ref().is_some_and(|t_site| {
                t_site.info.engine != new_source.info.engine || same_endpoint(t_site, &new_source)
            }) {
                sync.target = None;
            }
            sync.reset_plan();
        }
        self.load_tables_for_sync_source(tab_id, new_source, None, window, cx);
        self.refresh_sync_endpoints_if_needed(tab_id, window, cx);
        cx.notify();
    }

    pub(crate) fn select_sync_target(&mut self, tab_id: Uuid, key: &str, cx: &mut Context<Self>) {
        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            if sync.running.is_some() {
                return;
            }
            if let Some(found) = sync.targets.iter().find(|x| x.key == key).cloned() {
                if sync.target.as_ref().is_some_and(|cur| cur.key == found.key) {
                    return;
                }
                sync.target = Some(found);
                sync.endpoint_fingerprint.target_key = sync.target.as_ref().map(|x| x.key.clone());
                sync.reset_plan();
                cx.notify();
            }
        }
    }

    pub(crate) fn swap_sync_endpoints(&mut self, tab_id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some((old_source, old_target, checked)) = self.sync_by_tab(tab_id).and_then(|s| {
            if s.running.is_some() {
                return None;
            }
            let target = s.target.clone()?;
            let checked: std::collections::HashSet<String> = s
                .tables
                .iter()
                .filter(|(_, on)| *on)
                .map(|(n, _)| n.clone())
                .collect();
            Some((s.source.clone(), target, checked))
        }) else {
            return;
        };
        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            sync.source = old_target.clone();
            sync.target = Some(old_source);
            sync.reset_plan();
        }
        self.load_tables_for_sync_source(tab_id, old_target, Some(checked), window, cx);
        self.refresh_sync_endpoints_if_needed(tab_id, window, cx);
        cx.notify();
    }

    fn load_tables_for_sync_source(
        &mut self,
        tab_id: Uuid,
        source: Site,
        preserve_checked: Option<std::collections::HashSet<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Fast path: reuse table list from an open tab pointing at the exact same endpoint
        // when that schema's object list is already cached.
        let open_tables: Option<Vec<String>> = self.tabs.iter().find_map(|tab| {
            let s = tab.session.as_ref()?;
            let site = Site::from_session(s);
            if same_endpoint(&site, &source) && s.has_schema_objects_loaded(&source.schema) {
                Some(
                    s.objects_in_schema(&source.schema)
                        .iter()
                        .filter(|o| o.kind == ObjectKind::Table)
                        .map(|o| o.name.clone())
                        .collect(),
                )
            } else {
                None
            }
        });
        if let Some(names) = open_tables {
            if let Some(sync) = self.sync_by_tab_mut(tab_id) {
                sync.loading_tables = false;
                sync.tables = names
                    .into_iter()
                    .map(|n| {
                        let on = preserve_checked
                            .as_ref()
                            .is_some_and(|set| set.contains(&n));
                        (n, on)
                    })
                    .collect();
                cx.notify();
            }
            return;
        }

        // Fallback: fetch table list asynchronously from the same-server database.
        if let Some(sync) = self.sync_by_tab_mut(tab_id) {
            sync.loading_tables = true;
            sync.tables.clear();
            cx.notify();
        }
        let expected_key = source.key.clone();
        let task = tokio_rt().spawn(async move {
            let end = source.open().await?;
            let objects = end.connection.list_objects(&end.namespace).await?;
            let _ = end.connection.close().await;
            Ok::<_, AceError>(
                objects
                    .into_iter()
                    .filter(|o| o.kind == ObjectKind::Table)
                    .map(|o| o.name)
                    .collect::<Vec<_>>(),
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task
                .await
                .unwrap_or_else(|e| Err(AceError::msg(e.to_string())));
            this.update_in(cx, |app, _, cx| {
                if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                    if sync.source.key != expected_key {
                        return;
                    }
                    sync.loading_tables = false;
                    match result {
                        Ok(names) => {
                            sync.tables = names
                                .into_iter()
                                .map(|n| {
                                    let on = preserve_checked
                                        .as_ref()
                                        .is_some_and(|set| set.contains(&n));
                                    (n, on)
                                })
                                .collect();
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
}
