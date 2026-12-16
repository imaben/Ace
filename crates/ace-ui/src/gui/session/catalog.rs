//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::favorites::save_favorite_passwords;
use crate::gui::root::AceApp;
use crate::gui::runtime::{
    connect_session, fetch_database_columns, relation_table_names,
    tokio_rt,
};
use crate::gui::state::LoadingScope;
use crate::i18n::{t_str, tf, Msg};
use ace_core::{
    AceResult, EngineKind,
};
use ace_sql::database_switch_reconnects;
use gpui_kit::component::select::SearchableVec;
use gpui_kit::component::IndexPath;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

impl AceApp {
    pub(crate) fn switch_database(
        &mut self,
        database: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let already_connecting = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| t.draft.connecting);
        let Some(session) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        if session.current_db == database {
            return;
        }
        // Postgres and Kingbase cannot change database on a live connection, so
        // Ace opens a new one. Keep the workspace session on screen until that
        // connection succeeds — clearing it first would flash the connection
        // (home) screen, and a failed reconnect would leave the user there.
        if database_switch_reconnects(session.info.engine) {
            if session.loading.objects() || already_connecting {
                return;
            }
            let mut info = session.info.clone();
            info.database = Some(database.clone());
            let console = session.console.clone();
            let old_conn = session.conn.clone();
            if let Some(session) = self.active_tab().session.as_ref() {
                self.save_session_query_draft(session, cx);
            }
            let Some(session) = self.active_tab_mut().session.as_mut() else {
                return;
            };
            session.loading.begin(
                LoadingScope::Objects,
                tf(Msg::LoadingDatabase, &[("name", &database)]),
            );
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.draft.connecting = true;
                tab.draft.form_error = None;
            }
            cx.notify();

            let info_for_bg = info.clone();
            let console_for_bg = console.clone();
            cx.spawn_in(window, async move |this, cx| {
                let res = tokio_rt()
                    .spawn(async move { connect_session(&info_for_bg, console_for_bg, None).await })
                    .await
                    .unwrap_or_else(|e| Err(ace_core::AceError::Connection(e.to_string())));

                this.update_in(cx, |this, window, cx| {
                    match res {
                        Ok(bundle) => {
                            tokio_rt().spawn(async move {
                                let _ = old_conn.close().await;
                            });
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
                            if let Some(session) = this.session_by_tab_mut(tab_id) {
                                let key = session.query_draft_key.clone();
                                let editor = session.query_editor.clone();
                                this.restore_query_draft(&editor, &key, window, cx);
                            }
                        }
                        Err(e) => {
                            if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.draft.connecting = false;
                            }
                            if let Some(s) = this.session_by_tab_mut(tab_id) {
                                s.loading.end(LoadingScope::Objects);
                                s.status = e.to_string();
                            }
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
            return;
        }
        let conn = session.conn.clone();
        let is_oracle = session.info.engine == EngineKind::Oracle;
        let expected_conn_id = conn.id();
        session.objects_load_seq = session.objects_load_seq.wrapping_add(1);
        session.invalidate_all_schema_loads();
        session.search_seq = session.search_seq.wrapping_add(1);
        let req_seq = session.objects_load_seq;
        session.loading.begin(
            LoadingScope::Objects,
            tf(Msg::LoadingDatabase, &[("name", &database)]),
        );
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    let objects = if is_oracle {
                        let objects = conn.list_objects(&database).await?;
                        conn.use_database(&database).await?;
                        objects
                    } else {
                        conn.use_database(&database).await?;
                        conn.list_objects(&database).await?
                    };
                    AceResult::Ok((database, objects))
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    if s.conn.id() != expected_conn_id || s.objects_load_seq != req_seq {
                        cx.notify();
                        return;
                    }
                    match res {
                        Ok((db, objects)) => {
                            let raw_conn = s.raw_conn.clone();
                            let engine = s.info.engine;
                            let catalog = s.schema_catalog.clone();
                            let tbl_names = relation_table_names(&objects);
                            catalog.set_objects(db.clone(), db.clone(), &objects);
                            let db_bg = db.clone();
                            tokio_rt().spawn(async move {
                                let cols =
                                    fetch_database_columns(&raw_conn, engine, &db_bg, &tbl_names)
                                        .await;
                                catalog.set_schema_columns(&db_bg, cols);
                            });

                            s.current_db = db.clone();
                            s.current_schema = db.clone();
                            s.query_schema = db.clone();
                            s.schemas.clear();
                            s.schema_objects.clear();
                            s.expanded_schemas.clear();
                            s.search_matches.clear();
                            s.search_query.clear();
                            s.search_seq = s.search_seq.wrapping_add(1);
                            s.schema_load_seqs.clear();
                            s.objects = objects;
                            s.table_load_seq = s.table_load_seq.wrapping_add(1);
                            if let Some(prev) = s.active_cancel.take() {
                                prev.cancel();
                            }
                            s.selected_table = None;
                            s.selected_kind = None;
                            s.invalidate_row_count();
                            s.table_meta = None;
                            s.triggers.clear();
                            s.selected_cell = None;
                            s.content_columns.clear();
                            s.query_result_origins.clear();
                            s.clear_content_page(cx);
                            s.structure_table.update(cx, |t, cx| {
                                t.delegate_mut().clear();
                                t.refresh(cx);
                            });
                            s.index_table.update(cx, |t, cx| {
                                t.delegate_mut().clear();
                                t.refresh(cx);
                            });
                            s.relation_table.update(cx, |t, cx| {
                                t.delegate_mut().clear();
                                t.refresh(cx);
                            });
                            s.trigger_table.update(cx, |t, cx| {
                                t.delegate_mut().clear();
                                t.refresh(cx);
                            });
                            s.status = if engine == EngineKind::Oracle {
                                tf(Msg::SchemaLabel, &[("schema", &db)])
                            } else {
                                tf(Msg::DatabaseLabel, &[("db", &db)])
                            };
                        }
                        Err(e) => {
                            let msg = if is_oracle {
                                let previous =
                                    s.databases.iter().position(|name| name == &s.current_db);
                                s.db_select.update(cx, |state, cx| {
                                    state.set_selected_index(
                                        previous.map(IndexPath::new),
                                        window,
                                        cx,
                                    );
                                });
                                Msg::SwitchSchemaError
                            } else {
                                Msg::SwitchDbError
                            };
                            s.status = tf(msg, &[("error", &e.to_string())]);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn refresh_databases_and_tables(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(session) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let conn = session.conn.clone();
        let expected_conn_id = conn.id();
        let uses_schema = session.uses_schema_browser();
        let active_schema = session.object_schema().to_string();
        let query_schema = session.query_schema.clone();
        let mut target_schemas: Vec<String> = if uses_schema {
            let mut list: Vec<String> = session.expanded_schemas.iter().cloned().collect();
            if !active_schema.is_empty() && !list.iter().any(|s| s == &active_schema) {
                list.push(active_schema.clone());
            }
            if !query_schema.is_empty() && !list.iter().any(|s| s == &query_schema) {
                list.push(query_schema.clone());
            }
            list
        } else if active_schema.is_empty() {
            Vec::new()
        } else {
            vec![active_schema.clone()]
        };
        target_schemas.sort();
        target_schemas.dedup();

        session.objects_load_seq = session.objects_load_seq.wrapping_add(1);
        session.invalidate_all_schema_loads();
        session.search_seq = session.search_seq.wrapping_add(1);
        let req_seq = session.objects_load_seq;
        session
            .loading
            .begin(LoadingScope::Objects, t_str(Msg::RefreshingDatabases));
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    let dbs = conn.list_databases().await?;
                    let schemas = if uses_schema {
                        conn.list_schemas().await.unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    let mut fetched: Vec<(String, Vec<ace_driver::meta::DatabaseObject>)> =
                        Vec::new();
                    for sch in target_schemas {
                        if uses_schema && !schemas.is_empty() && !schemas.iter().any(|s| s == &sch)
                        {
                            continue;
                        }
                        if let Ok(objs) = conn.list_objects(&sch).await {
                            fetched.push((sch, objs));
                        }
                    }
                    AceResult::Ok((dbs, schemas, fetched))
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                let mut rerun_search = false;
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    if s.conn.id() != expected_conn_id || s.objects_load_seq != req_seq {
                        cx.notify();
                        return;
                    }
                    match res {
                        Ok((dbs, schemas, fetched)) => {
                            let cur = s.current_db.clone();
                            s.schema_catalog.set_databases(dbs.clone());
                            if s.uses_schema_browser() {
                                let refreshed_set: HashSet<String> =
                                    fetched.iter().map(|(sch, _)| sch.clone()).collect();
                                s.schemas = schemas.clone();
                                s.prune_and_invalidate_schemas(&schemas, &refreshed_set);
                                s.schema_catalog.retain_schemas(&schemas, &refreshed_set);
                                s.search_matches.clear();
                                s.search_seq = s.search_seq.wrapping_add(1);
                                rerun_search = !s.object_filter.read(cx).value().trim().is_empty();

                                for (sch, objs) in &fetched {
                                    s.replace_schema_objects(sch, objs.clone());
                                    if sch == &active_schema {
                                        s.expanded_schemas.insert(sch.clone());
                                    }
                                    s.schema_catalog.set_schema_tables(sch, objs);

                                    let raw_conn = s.raw_conn.clone();
                                    let engine = s.info.engine;
                                    let catalog = s.schema_catalog.clone();
                                    let tbl_names = relation_table_names(objs);
                                    let sch_bg = sch.clone();
                                    tokio_rt().spawn(async move {
                                        let cols = fetch_database_columns(
                                            &raw_conn,
                                            engine,
                                            &sch_bg,
                                            &tbl_names,
                                        )
                                        .await;
                                        catalog.set_schema_columns(&sch_bg, cols);
                                    });
                                }
                                let query_sch = s.query_schema.clone();
                                s.schema_catalog.set_active_schema(&query_sch);
                            } else {
                                s.schemas.clear();
                                s.schema_objects.clear();
                                s.expanded_schemas.clear();
                                s.schema_catalog.set_schemas(Vec::new());
                                let objs = fetched
                                    .into_iter()
                                    .next()
                                    .map(|(_, o)| o)
                                    .unwrap_or_default();
                                s.schema_catalog
                                    .set_objects(cur.clone(), active_schema.clone(), &objs);
                                let raw_conn = s.raw_conn.clone();
                                let engine = s.info.engine;
                                let catalog = s.schema_catalog.clone();
                                let tbl_names = relation_table_names(&objs);
                                let db_bg = active_schema.clone();
                                tokio_rt().spawn(async move {
                                    let cols = fetch_database_columns(
                                        &raw_conn,
                                        engine,
                                        &db_bg,
                                        &tbl_names,
                                    )
                                    .await;
                                    catalog.set_schema_columns(&db_bg, cols);
                                });
                                s.replace_schema_objects(&active_schema, objs);
                            }

                            s.databases = dbs.clone();
                            let items: Vec<SharedString> =
                                dbs.into_iter().map(Into::into).collect();
                            let sel = s
                                .databases
                                .iter()
                                .position(|d| d == &cur)
                                .map(IndexPath::new);
                            s.db_select.update(cx, |sel_state, cx| {
                                sel_state.set_items(SearchableVec::new(items), window, cx);
                                sel_state.set_selected_index(sel, window, cx);
                            });
                            let total_count = if s.uses_schema_browser() {
                                s.schema_objects.values().map(|v| v.len()).sum()
                            } else {
                                s.objects.len()
                            };
                            s.status = tf(
                                Msg::RefreshedObjects,
                                &[("count", &total_count.to_string())],
                            );
                        }
                        Err(e) => s.status = tf(Msg::RefreshFailed, &[("error", &e.to_string())]),
                    }
                }
                if rerun_search {
                    this.schedule_schema_search(tab_id, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn refresh_current_database_objects(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        self.refresh_database_objects_in(tab_id, window, cx);
    }

    pub(super) fn refresh_database_objects_in(
        &mut self,
        tab_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        let active_schema = session.object_schema().to_string();
        if active_schema.is_empty() && !session.uses_schema_browser() {
            return;
        }
        let conn = session.conn.clone();
        let expected_conn_id = conn.id();
        let uses_schema = session.uses_schema_browser();
        let query_schema = session.query_schema.clone();
        let mut target_schemas: Vec<String> = if uses_schema {
            let mut list: Vec<String> = session.expanded_schemas.iter().cloned().collect();
            if !active_schema.is_empty() && !list.iter().any(|s| s == &active_schema) {
                list.push(active_schema.clone());
            }
            if !query_schema.is_empty() && !list.iter().any(|s| s == &query_schema) {
                list.push(query_schema.clone());
            }
            list
        } else {
            vec![active_schema.clone()]
        };
        target_schemas.sort();
        target_schemas.dedup();

        session.objects_load_seq = session.objects_load_seq.wrapping_add(1);
        session.invalidate_all_schema_loads();
        session.search_seq = session.search_seq.wrapping_add(1);
        let req_seq = session.objects_load_seq;
        session
            .loading
            .begin(LoadingScope::Objects, t_str(Msg::RefreshingTables));
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    if uses_schema {
                        let schemas = conn.list_schemas().await?;
                        let mut fetched = Vec::new();
                        for sch in target_schemas {
                            if !schemas.iter().any(|s| s == &sch) {
                                continue;
                            }
                            if let Ok(objs) = conn.list_objects(&sch).await {
                                fetched.push((sch, objs));
                            }
                        }
                        AceResult::Ok((Some(schemas), fetched))
                    } else {
                        let objs = conn.list_objects(&active_schema).await?;
                        AceResult::Ok((None, vec![(active_schema, objs)]))
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, window, cx| {
                let mut rerun_search = false;
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    if s.conn.id() != expected_conn_id || s.objects_load_seq != req_seq {
                        cx.notify();
                        return;
                    }
                    match res {
                        Ok((schemas_opt, fetched)) => {
                            let cur = s.current_db.clone();
                            if s.uses_schema_browser() {
                                let refreshed_set: HashSet<String> =
                                    fetched.iter().map(|(sch, _)| sch.clone()).collect();
                                if let Some(schemas) = schemas_opt {
                                    s.schemas = schemas.clone();
                                    s.prune_and_invalidate_schemas(&schemas, &refreshed_set);
                                    s.schema_catalog.retain_schemas(&schemas, &refreshed_set);
                                }
                                s.search_matches.clear();
                                s.search_seq = s.search_seq.wrapping_add(1);
                                rerun_search = !s.object_filter.read(cx).value().trim().is_empty();
                                for (sch, objs) in &fetched {
                                    s.replace_schema_objects(sch, objs.clone());
                                    s.schema_catalog.set_schema_tables(sch, objs);

                                    let raw_conn = s.raw_conn.clone();
                                    let engine = s.info.engine;
                                    let catalog = s.schema_catalog.clone();
                                    let tbl_names = relation_table_names(objs);
                                    let sch_bg = sch.clone();
                                    tokio_rt().spawn(async move {
                                        let cols = fetch_database_columns(
                                            &raw_conn,
                                            engine,
                                            &sch_bg,
                                            &tbl_names,
                                        )
                                        .await;
                                        catalog.set_schema_columns(&sch_bg, cols);
                                    });
                                }
                                let query_sch = s.query_schema.clone();
                                s.schema_catalog.set_active_schema(&query_sch);
                                let total_count: usize =
                                    s.schema_objects.values().map(|v| v.len()).sum();
                                s.status = tf(
                                    Msg::ObjectsCount,
                                    &[("count", &total_count.to_string())],
                                );
                            } else if let Some((sch, objs)) = fetched.into_iter().next() {
                                s.schema_catalog
                                    .set_objects(cur.clone(), sch.clone(), &objs);
                                let raw_conn = s.raw_conn.clone();
                                let engine = s.info.engine;
                                let catalog = s.schema_catalog.clone();
                                let tbl_names = relation_table_names(&objs);
                                let sch_bg = sch.clone();
                                tokio_rt().spawn(async move {
                                    let cols = fetch_database_columns(
                                        &raw_conn,
                                        engine,
                                        &sch_bg,
                                        &tbl_names,
                                    )
                                    .await;
                                    catalog.set_schema_columns(&sch_bg, cols);
                                });
                                let count = objs.len();
                                s.replace_schema_objects(&sch, objs);
                                s.status = tf(Msg::ObjectsCount, &[("count", &count.to_string())]);
                            }
                        }
                        Err(e) => s.status = tf(Msg::ErrorWithMsg, &[("error", &e.to_string())]),
                    }
                }
                if rerun_search {
                    this.schedule_schema_search(tab_id, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Refresh a single schema's objects & autocomplete columns without touching other schemas.
    pub(crate) fn refresh_schema_objects(
        &mut self,
        schema: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        if schema.is_empty() {
            return;
        }
        let conn = session.conn.clone();
        let expected_conn_id = conn.id();
        let seq_entry = session.schema_load_seqs.entry(schema.clone()).or_insert(0);
        *seq_entry = seq_entry.wrapping_add(1);
        let req_seq = *seq_entry;
        session.loading.begin(
            LoadingScope::Objects,
            tf(Msg::LoadingSchema, &[("name", &schema)]),
        );
        cx.notify();

        let schema_bg = schema.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move { conn.list_objects(&schema_bg).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));
            this.update_in(cx, |this, _window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Objects);
                    if s.conn.id() != expected_conn_id
                        || s.schema_load_seqs.get(&schema).copied() != Some(req_seq)
                    {
                        cx.notify();
                        return;
                    }
                    match res {
                        Ok(objs) => {
                            let count = objs.len();
                            s.schema_catalog.set_schema_tables(&schema, &objs);
                            let raw_conn = s.raw_conn.clone();
                            let engine = s.info.engine;
                            let catalog = s.schema_catalog.clone();
                            let tbl_names = relation_table_names(&objs);
                            let schema_for_cols = schema.clone();
                            tokio_rt().spawn(async move {
                                let cols = fetch_database_columns(
                                    &raw_conn,
                                    engine,
                                    &schema_for_cols,
                                    &tbl_names,
                                )
                                .await;
                                catalog.set_schema_columns(&schema_for_cols, cols);
                            });
                            s.replace_schema_objects(&schema, objs);
                            s.search_matches.remove(&schema);
                            s.status = tf(Msg::ObjectsCount, &[("count", &count.to_string())]);
                        }
                        Err(e) => s.status = tf(Msg::ErrorWithMsg, &[("error", &e.to_string())]),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Debounced cross-schema metadata search so collapsed schemas are searchable.
    pub(crate) fn schedule_schema_search(
        &mut self,
        tab_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        if !session.uses_schema_browser() {
            return;
        }
        let query = session.object_filter.read(cx).value().trim().to_string();
        session.search_seq = session.search_seq.wrapping_add(1);
        let seq = session.search_seq;
        session.search_query = query.clone();
        if query.is_empty() {
            session.search_matches.clear();
            return;
        }
        let raw_conn = session.raw_conn.clone();
        let expected_conn_id = session.conn.id();
        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    raw_conn.search_objects(&query).await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    if s.conn.id() != expected_conn_id || s.search_seq != seq {
                        return;
                    }
                    if let Ok(rows) = res {
                        let mut grouped: HashMap<String, Vec<ace_driver::meta::DatabaseObject>> =
                            HashMap::new();
                        for (schema, obj) in rows {
                            grouped.entry(schema).or_default().push(obj);
                        }
                        s.search_matches = grouped;
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
