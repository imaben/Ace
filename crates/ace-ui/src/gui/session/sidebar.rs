//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::session::apply_structure_to_session;
use crate::gui::root::{
    set_input_val,
    AceApp,
};
use crate::gui::runtime::{
    fetch_database_columns, fetch_structure, fetch_table_page, relation_table_names,
    tokio_rt,
};
use crate::gui::state::{
    LoadingScope, ObjectAction,
};
use crate::gui::window_tabs::snapshot_for_duplicate;
use crate::i18n::{t, t_str, tf, Msg};
use crate::views::MainViewTab;
use ace_driver::meta::ObjectKind;
use ace_driver::query::CancelToken;
use ace_store::HistoryStore;
use gpui_kit::component::select::SearchableVec;
use gpui_kit::component::IndexPath;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    /// Select a sidebar object identified by schema, name and kind.
    pub(crate) fn select_sidebar_object(
        &mut self,
        schema: String,
        table: String,
        kind: ObjectKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        if let Some(session) = self.session_by_tab_mut(tab_id) {
            if session.uses_schema_browser() {
                session.current_schema = schema.clone();
                if let Some(objs) = session.schema_objects.get(&schema).cloned() {
                    session.objects = objs;
                }
            }
        }
        self.select_table_kind_in(tab_id, table, Some(kind), window, cx);
    }

    pub(crate) fn toggle_sidebar_group(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(session) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        if !session.collapsed_sidebar_groups.remove(&key) {
            session.collapsed_sidebar_groups.insert(key);
        }
        cx.notify();
    }

    pub(crate) fn toggle_schema_expanded(
        &mut self,
        schema: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.active_tab().id;
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        if session.expanded_schemas.contains(&schema) {
            session.expanded_schemas.remove(&schema);
            cx.notify();
            return;
        }
        self.expand_schema_in(tab_id, schema, window, cx);
    }

    pub(crate) fn expand_schema_in(
        &mut self,
        tab_id: Uuid,
        schema: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        session.expanded_schemas.insert(schema.clone());
        if session.schema_objects.contains_key(&schema) {
            cx.notify();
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
        cx.spawn_in(window, async move |this, cx| {
            let schema_bg = schema.clone();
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
                            // Expanding a schema folder only caches its objects for completion;
                            // it must NOT switch `current_schema` or clear other schemas' columns.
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
                        Err(e) => {
                            s.expanded_schemas.remove(&schema);
                            s.status = tf(Msg::ErrorWithMsg, &[("error", &e.to_string())]);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn select_table_kind_in(
        &mut self,
        tab_id: Uuid,
        table: String,
        kind: Option<ObjectKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page_size = ace_store::load_settings()
            .unwrap_or_default()
            .table
            .page_size();
        let Some(session) = self.session_by_tab_mut(tab_id) else {
            return;
        };
        session.page_size = page_size;
        let conn = session.conn.clone();
        let expected_conn_id = conn.id();
        let db = session.object_schema().to_string();

        // Always bump request sequence and cancel any in-flight load before returning
        // or spawning new work, so stale responses from a previous table can never
        // overwrite a routine or newly selected object.
        session.table_load_seq = session.table_load_seq.wrapping_add(1);
        let seq = session.table_load_seq;
        if let Some(prev) = session.active_cancel.take() {
            prev.cancel();
        }

        session.selected_kind = match kind {
            Some(k) => Some(k),
            None if session.selected_table.as_deref() == Some(table.as_str())
                && session.selected_kind.is_some() =>
            {
                session.selected_kind
            }
            None => session.infer_object_kind(&db, &table),
        };
        let expected_kind = session.selected_kind;
        session.selected_table = Some(table.clone());
        session.table_meta = None;
        session.triggers.clear();
        session.row_count = None;
        session.row_count_is_estimate = false;
        session.page_offset = 0;
        session.sort_column = None;
        session.sort_desc = false;
        session.where_clause = None;
        session.selected_cell = None;
        session.selected_structure_row = None;
        session.selected_index_row = None;
        session.selected_relation_row = None;
        session.selected_trigger_row = None;
        session.content_columns.clear();
        session.content_raw = None;

        // Functions/procedures (and other non-browsable kinds) clear all detail panes and stop.
        if !session.can_perform(&db, &table, expected_kind, ObjectAction::BrowseData) {
            let comment_in = session.table_comment_input.clone();
            session.content_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear();
                t.refresh(cx);
            });
            session.structure_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear();
                t.refresh(cx);
            });
            session.index_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear();
                t.refresh(cx);
            });
            session.relation_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear();
                t.refresh(cx);
            });
            session.trigger_table.update(cx, |t, cx| {
                t.clear_selection(cx);
                t.delegate_mut().clear();
                t.refresh(cx);
            });
            set_input_val(&comment_in, "", window, cx);
            if session.is_selected_routine() {
                session.status = tf(
                    Msg::RoutineBrowseOnly,
                    &[("schema", &db), ("name", &table)],
                );
            } else {
                session.status = t_str(Msg::UnsupportedObjectOperation).to_string();
            }
            cx.notify();
            return;
        }

        let cancel = CancelToken::new();
        session.active_cancel = Some(cancel.child());
        session.loading.begin(
            LoadingScope::Structure,
            tf(Msg::LoadingTable, &[("table", &table)]),
        );
        session.loading.begin(
            LoadingScope::Content,
            tf(Msg::LoadingTable, &[("table", &table)]),
        );
        let filter_inp = session.content_filter_value.clone();
        set_input_val(&filter_inp, "", window, cx);
        cx.notify();

        let tbl_a = table.clone();
        let tbl_b = table.clone();
        let conn_a = conn.clone();
        let db_a = db.clone();
        let expected_table = table.clone();
        let expected_schema = db.clone();
        let metadata_table = table.clone();
        let metadata_schema = db.clone();

        cx.spawn_in(window, async move |this, cx| {
            let content_res = tokio_rt()
                .spawn(async move {
                    fetch_table_page(&conn, &db, &tbl_b, page_size, 0, None, None, cancel).await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Content);
                    if s.conn.id() != expected_conn_id
                        || s.table_load_seq != seq
                        || s.object_schema() != expected_schema
                        || s.selected_table.as_deref() != Some(expected_table.as_str())
                        || s.selected_kind != expected_kind
                    {
                        cx.notify();
                        return;
                    }
                    s.active_cancel = None;
                    match content_res {
                        Ok(page) => {
                            s.content_columns = page.columns.clone();
                            s.update_page_row_count(page.total_count, page.cells.len(), 0);
                            s.content_raw = Some(page.raw_result);
                            let mut filter_items: Vec<SharedString> = vec![t(Msg::CustomWhere)];
                            filter_items.extend(page.columns.iter().cloned().map(Into::into));
                            s.filter_col_select.update(cx, |sel, cx| {
                                sel.set_items(SearchableVec::new(filter_items), window, cx);
                                sel.set_selected_index(Some(IndexPath::new(0)), window, cx);
                            });
                            s.content_table.update(cx, |t, cx| {
                                t.clear_selection(cx);
                                t.delegate_mut()
                                    .set_data(page.columns, page.cells, None, false);
                                t.refresh(cx);
                            });
                            s.status = tf(
                                Msg::TableRows,
                                &[
                                    ("db", &s.current_db),
                                    ("table", &table),
                                    ("count", &s.row_count_label()),
                                ],
                            );
                        }
                        Err(ace_core::AceError::Cancelled) => {
                            s.status = t_str(Msg::QueryCancelled).to_string();
                        }
                        Err(e) => {
                            s.status = tf(Msg::ContentError, &[("error", &e.to_string())]);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
            let struct_res = tokio_rt()
                .spawn(async move { fetch_structure(&conn_a, &db_a, &tbl_a).await })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            // Load metadata after displaying the first page.
            this.update_in(cx, |this, window, cx| {
                if let Some(s) = this.session_by_tab_mut(tab_id) {
                    s.loading.end(LoadingScope::Structure);
                    if s.conn.id() == expected_conn_id
                        && s.table_load_seq == seq
                        && s.selected_table.as_deref() == Some(metadata_table.as_str())
                        && s.object_schema() == metadata_schema
                        && s.selected_kind == expected_kind
                    {
                        if let Ok((meta, triggers)) = struct_res {
                            apply_structure_to_session(s, meta, triggers, window, cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn reload_selected_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab_id = self.active_tab().id;
        let sel = self
            .active_tab()
            .session
            .as_ref()
            .and_then(|s| s.selected_table.clone().map(|t| (t, s.selected_kind)));
        if let Some((table, kind)) = sel {
            self.select_table_kind_in(tab_id, table, kind, window, cx);
        }
    }

    pub(crate) fn toggle_pin_selected_table(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let db = s.object_schema().to_string();
        self.toggle_pin_table(&db, &table, cx);
    }

    pub(crate) fn toggle_pin_table(&mut self, db: &str, table: &str, cx: &mut Context<Self>) {
        let key = (db.to_string(), table.to_string());
        if let Ok(store) = HistoryStore::open() {
            if self.pinned_tables.contains(&key) {
                let _ = store.unpin_table(db, table);
                self.pinned_tables.retain(|p| p != &key);
            } else {
                let _ = store.pin_table(db, table);
                self.pinned_tables.push(key);
            }
        }
        cx.notify();
    }

    pub(crate) fn unpin_table_if_pinned(&mut self, db: &str, table: &str) {
        let key = (db.to_string(), table.to_string());
        if !self.pinned_tables.contains(&key) {
            return;
        }
        if let Ok(store) = HistoryStore::open() {
            let _ = store.unpin_table(db, table);
        }
        self.pinned_tables.retain(|p| p != &key);
    }

    pub(crate) fn retarget_pinned_table(&mut self, db: &str, old_name: &str, new_name: &str) {
        let old = (db.to_string(), old_name.to_string());
        if !self.pinned_tables.contains(&old) {
            return;
        }
        if let Ok(store) = HistoryStore::open() {
            let _ = store.unpin_table(db, old_name);
            let _ = store.pin_table(db, new_name);
        }
        self.pinned_tables.retain(|p| p != &old);
        let new = (db.to_string(), new_name.to_string());
        if !self.pinned_tables.contains(&new) {
            self.pinned_tables.push(new);
        }
    }

    pub(crate) fn copy_table_name(&mut self, database: &str, table: &str, cx: &mut Context<Self>) {
        let text = crate::gui::table_list_menu::copy_table_name_text(database, table);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_session_status(t_str(Msg::TableNameCopied), cx);
    }

    pub(crate) fn open_table_in_new_window(
        &mut self,
        schema: String,
        table: String,
        kind: Option<ObjectKind>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.active_tab().session.as_ref() else {
            return;
        };
        let selected_schema = if schema.is_empty() {
            None
        } else {
            Some(schema)
        };
        let snapshot = snapshot_for_duplicate(
            &session.info,
            &session.current_db,
            selected_schema,
            Some(table),
            kind,
            MainViewTab::Content,
            String::new(),
        );
        crate::gui::root::open_connected_window(snapshot, cx);
    }

    /// Stop the in-flight content/query request: flip the cancel token, bump
    /// load seq so late results are ignored, clear loading UI, and ask the
    /// server to kill the backend query when supported.
    pub(crate) fn cancel_active_work(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        let Some(cancel) = session.active_cancel.take() else {
            return;
        };
        cancel.cancel();
        session.table_load_seq = session.table_load_seq.wrapping_add(1);
        while session.loading.content() {
            session.loading.end(LoadingScope::Content);
        }
        while session.loading.query() {
            session.loading.end(LoadingScope::Query);
        }
        session.status = t_str(Msg::QueryCancelled).to_string();
        if session.main_tab == MainViewTab::CustomQuery {
            session.query_error = None;
            session.query_message = t_str(Msg::QueryCancelled).to_string();
        }
        cx.notify();
    }
}
