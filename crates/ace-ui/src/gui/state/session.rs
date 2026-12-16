//! Connected workspace session state.

use crate::gui::console::ConsoleLog;
use crate::gui::data_grid::AceGridDelegate;
use crate::gui::sql_complete::SchemaCatalog;
use crate::views::MainViewTab;
use ace_core::ConnectionInfo;
use ace_driver::meta::{DatabaseObject, ObjectKind, ServerInfo, TableMeta, TriggerMeta};
use ace_driver::result::QueryResult;
use ace_driver::Connection;
use ace_sql::DdlCatalog;
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::component::select::{SearchableVec, SelectState};
use gpui_kit::component::table::TableState;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::loading::LoadingTracker;
use super::modal::QueryCellEdit;
use super::permissions::{object_allows, ObjectAction, ObjectRef, sidebar_row_matches_selection};
use super::tab::QueryDrawerTab;

/// Execution-time origin recorded alongside each custom query result set.
#[derive(Debug, Clone, Default)]
pub struct QueryResultOrigin {
    pub source_sql: String,
    /// Schema (or MySQL database / SQLite `main`) that actually served this result at
    /// execution time. `None` means the source schema could not be reliably determined
    /// (for example an unqualified PostgreSQL table whose `search_path` target could not
    /// be resolved) — in that case result-grid UPDATE and DELETE must be disabled.
    pub resolved_schema: Option<String>,
    /// Whether the resolved relation is known to be a view / materialized view.
    pub resolved_is_view: Option<bool>,
}

/// A live connected database workspace inside a tab.
pub struct WorkspaceSession {
    pub info: ConnectionInfo,
    pub conn: Arc<dyn Connection>,
    pub raw_conn: Arc<dyn Connection>,
    pub schema_catalog: SchemaCatalog,
    pub ddl_catalog: DdlCatalog,
    pub server_info: Option<ServerInfo>,
    pub console: ConsoleLog,
    pub console_open: bool,
    pub console_filter: Entity<InputState>,

    pub databases: Vec<String>,
    pub current_db: String,
    /// Sidebar-selected object namespace for browsing, metadata, and DDL.
    /// PostgreSQL schema (`public` by default), MySQL/MariaDB database, or SQLite `main`.
    pub current_schema: String,
    /// Connection's actual default schema used by custom SQL queries (Postgres `search_path`
    /// head, MySQL active database, or SQLite `main`). Independent of sidebar selection so
    /// clicking a table in another schema never redirects unqualified SQL query edits.
    pub query_schema: String,
    /// Schemas in the current database (Postgres/Kingbase). Empty for MySQL/SQLite.
    pub schemas: Vec<String>,
    /// Objects keyed by schema for the Postgres/Kingbase sidebar.
    pub schema_objects: HashMap<String, Vec<DatabaseObject>>,
    /// Expanded schema nodes in the sidebar.
    pub expanded_schemas: HashSet<String>,
    /// Collapsed kind groups (tables / views / ...) in the Postgres/Kingbase
    /// schema tree, keyed by "schema\x1fprefix". Groups are expanded by default.
    pub collapsed_sidebar_groups: HashSet<String>,
    pub db_select: Entity<SelectState<SearchableVec<SharedString>>>,

    pub objects: Vec<DatabaseObject>,
    pub object_filter: Entity<InputState>,
    pub object_list_scroll: UniformListScrollHandle,
    /// Cross-schema matches discovered via debounced catalog search for collapsed schemas.
    pub search_matches: HashMap<String, Vec<DatabaseObject>>,
    pub search_query: String,
    pub search_seq: u64,
    pub selected_table: Option<String>,
    /// Kind of the selected sidebar object. A view and a function (or a table)
    /// may share a name inside one schema, so selection is identified by
    /// (schema, name, kind). None when the kind is unknown.
    pub selected_kind: Option<ObjectKind>,
    pub main_tab: MainViewTab,

    // Structure view
    pub table_meta: Option<TableMeta>,
    pub triggers: Vec<TriggerMeta>,
    pub structure_table: Entity<TableState<AceGridDelegate>>,
    pub index_table: Entity<TableState<AceGridDelegate>>,
    pub relation_table: Entity<TableState<AceGridDelegate>>,
    pub trigger_table: Entity<TableState<AceGridDelegate>>,
    pub selected_structure_row: Option<usize>,
    pub selected_index_row: Option<usize>,
    pub selected_relation_row: Option<usize>,
    pub selected_trigger_row: Option<usize>,

    // Content view
    pub content_table: Entity<TableState<AceGridDelegate>>,
    pub content_columns: Vec<String>,
    pub content_raw: Option<QueryResult>,
    pub row_count: Option<u64>,
    pub row_count_is_estimate: bool,
    pub page_offset: usize,
    pub page_size: usize,
    pub sort_column: Option<String>,
    pub sort_desc: bool,
    pub where_clause: Option<String>,
    pub filter_col_select: Entity<SelectState<SearchableVec<SharedString>>>,
    pub filter_op_select: Entity<SelectState<SearchableVec<SharedString>>>,
    pub content_filter_value: Entity<InputState>,
    pub selected_cell: Option<(usize, usize)>,
    pub cell_edit_input: Entity<InputState>,

    // Table info editable comment
    pub table_comment_input: Entity<InputState>,

    // Query view
    pub query_draft_key: String,
    pub query_editor: Entity<EditorState>,
    pub query_results: Vec<QueryResult>,
    pub query_source_sqls: Vec<String>,
    pub query_result_origins: Vec<QueryResultOrigin>,
    pub active_result_idx: usize,
    pub query_result_table: Entity<TableState<AceGridDelegate>>,
    pub query_message: String,
    pub query_error: Option<String>,
    pub query_cancel: Option<ace_driver::CancelToken>,
    pub query_drawer: QueryDrawerTab,
    pub query_drawer_open: bool,
    pub query_cell_edit_input: Entity<InputState>,
    pub query_edit: Option<QueryCellEdit>,
    pub query_edit_meta: Option<TableMeta>,
    pub query_edit_ignore_blur: bool,

    // General status & scoped loading tracker
    pub status: String,
    pub loading: LoadingTracker,
    pub table_load_seq: u64,
    /// Monotonic counter for database/full-object refreshes to discard stale responses.
    pub objects_load_seq: u64,
    /// Per-schema monotonic counters for schema expand/refresh requests.
    pub schema_load_seqs: HashMap<String, u64>,
    /// Cancel handle for the in-flight content/query request (if any).
    pub active_cancel: Option<ace_driver::query::CancelToken>,
    pub(crate) subscriptions: Vec<Subscription>,
}

impl WorkspaceSession {
    pub(crate) fn clear_content_page(&mut self, cx: &mut App) {
        self.content_raw = None;
        self.page_offset = 0;
        self.content_table.update(cx, |state, cx| {
            state.clear_selection(cx);
            state.delegate_mut().clear();
            state.refresh(cx);
        });
    }

    pub(crate) fn invalidate_row_count(&mut self) {
        self.row_count = None;
        self.row_count_is_estimate = false;
    }

    pub(crate) fn supports_gui_mutations(&self) -> bool {
        self.info.engine != ace_core::EngineKind::Oracle
    }

    pub(crate) fn can_edit_content(&self) -> bool {
        self.supports_gui_mutations()
            && (self.table_meta.is_some() || !self.loading.structure())
            && !self.loading.content()
    }

    pub(crate) fn update_page_row_count(
        &mut self,
        exact: Option<u64>,
        loaded: usize,
        offset: usize,
    ) {
        let estimate = if self.where_clause.is_none() {
            self.selected_object().and_then(|object| object.rows_estimate)
        } else {
            None
        };
        self.row_count =
            exact.or_else(|| estimate.map(|count| count.max(offset.saturating_add(loaded) as u64)));
        self.row_count_is_estimate = exact.is_none() && self.row_count.is_some();
    }

    pub(crate) fn row_count_label(&self) -> String {
        match self.row_count {
            Some(count) if self.row_count_is_estimate => format!("~{count}"),
            Some(count) => count.to_string(),
            None => "—".into(),
        }
    }

    /// Schema (or MySQL database) used for `list_objects`, `table_meta`, and DDL.
    pub fn object_schema(&self) -> &str {
        ace_sql::object_schema(
            self.info.engine,
            &self.current_db,
            Some(&self.current_schema),
        )
    }

    /// True when the sidebar shows a schema layer (Postgres / Kingbase).
    pub fn uses_schema_browser(&self) -> bool {
        self.info.engine.is_postgres_family()
    }

    /// Unified read accessor for objects in the currently active schema.
    pub fn current_objects(&self) -> &[DatabaseObject] {
        if self.uses_schema_browser() {
            self.objects_in_schema(self.object_schema())
        } else {
            &self.objects
        }
    }

    /// Unified read accessor for objects in a specific schema.
    pub fn objects_in_schema(&self, schema: &str) -> &[DatabaseObject] {
        if self.uses_schema_browser() {
            self.schema_objects
                .get(schema)
                .map(|v| v.as_slice())
                .unwrap_or(&[])
        } else if schema == self.object_schema() {
            &self.objects
        } else {
            &[]
        }
    }

    /// True when `schema` has already had its object list cached in memory.
    pub fn has_schema_objects_loaded(&self, schema: &str) -> bool {
        if self.uses_schema_browser() {
            self.schema_objects.contains_key(schema)
        } else {
            schema == self.object_schema()
        }
    }

    /// Unified write accessor that keeps `schema_objects` and `objects` synchronized.
    pub fn replace_schema_objects(&mut self, schema: &str, objects: Vec<DatabaseObject>) {
        if self.uses_schema_browser() {
            let is_current = self.object_schema() == schema;
            self.schema_objects
                .insert(schema.to_string(), objects.clone());
            if is_current {
                self.objects = objects;
            }
        } else if self.object_schema() == schema || self.current_schema.is_empty() {
            self.objects = objects;
        }
    }

    /// Drop caches for schemas that no longer exist on the server and invalidate
    /// collapsed schemas that were not refreshed in this pass so expanding them
    /// fetches fresh metadata.
    pub fn prune_and_invalidate_schemas(
        &mut self,
        valid_schemas: &[String],
        refreshed: &HashSet<String>,
    ) {
        let valid: HashSet<&str> = valid_schemas.iter().map(|s| s.as_str()).collect();
        self.expanded_schemas
            .retain(|s| valid.contains(s.as_str()));
        self.collapsed_sidebar_groups.retain(|key| {
            key.split('\u{1f}')
                .next()
                .is_some_and(|sch| valid.contains(sch))
        });
        self.schema_objects
            .retain(|s, _| valid.contains(s.as_str()) && refreshed.contains(s));
        self.search_matches
            .retain(|s, _| valid.contains(s.as_str()));
        self.schema_load_seqs
            .retain(|s, _| valid.contains(s.as_str()));
    }

    /// Bump all tracked per-schema load counters so any in-flight single-schema
    /// expand/refresh request is discarded once a full refresh or DB switch starts.
    pub fn invalidate_all_schema_loads(&mut self) {
        for seq in self.schema_load_seqs.values_mut() {
            *seq = seq.wrapping_add(1);
        }
    }

    pub fn find_object(&self, schema: &str, name: &str) -> Option<&DatabaseObject> {
        self.objects_in_schema(schema)
            .iter()
            .find(|o| o.name == name)
            .or_else(|| {
                self.search_matches
                    .get(schema)
                    .and_then(|v| v.iter().find(|o| o.name == name))
            })
    }

    fn objects_for_lookup(&self, schema: &str) -> &[DatabaseObject] {
        self.objects_in_schema(schema)
    }

    /// Like find_object, but restricted to one object kind.
    pub fn find_object_of_kind(
        &self,
        schema: &str,
        name: &str,
        kind: ObjectKind,
    ) -> Option<&DatabaseObject> {
        self.objects_for_lookup(schema)
            .iter()
            .find(|o| o.name == name && o.kind == kind)
            .or_else(|| {
                self.search_matches
                    .get(schema)
                    .and_then(|v| v.iter().find(|o| o.name == name && o.kind == kind))
            })
    }

    /// Kind to record when name is selected in schema without an explicit
    /// kind (reload, create, rename, duplicate). Returns None when the name is
    /// shared by objects of different kinds.
    pub fn infer_object_kind(&self, schema: &str, name: &str) -> Option<ObjectKind> {
        let mut found: Option<ObjectKind> = None;
        let iter = self
            .objects_for_lookup(schema)
            .iter()
            .chain(self.search_matches.get(schema).into_iter().flat_map(|v| v.iter()));
        for o in iter.filter(|o| o.name == name) {
            match found {
                None => found = Some(o.kind),
                Some(k) if k == o.kind => {}
                Some(_) => return None,
            }
        }
        found
    }

    /// Resolve the unambiguous `ObjectKind` for `(schema, name)`.
    pub fn resolved_object_kind(&self, schema: &str, name: &str) -> Option<ObjectKind> {
        if self.object_schema() == schema && self.selected_table.as_deref() == Some(name) {
            if let Some(kind) = self.selected_kind {
                return Some(kind);
            }
        }
        self.infer_object_kind(schema, name)
    }

    /// Kind of name when it is the currently selected object, if known.
    pub fn selected_kind_for(&self, name: &str) -> Option<ObjectKind> {
        if self.selected_table.as_deref() == Some(name) {
            self.selected_kind
        } else {
            None
        }
    }

    /// Canonical `ObjectRef` for the currently selected sidebar object, when its kind is known.
    pub fn selected_object_ref(&self) -> Option<ObjectRef> {
        let name = self.selected_table.as_ref()?;
        let schema = self.object_schema();
        let kind = self.resolved_object_kind(schema, name)?;
        Some(ObjectRef {
            database: self.current_db.clone(),
            schema: schema.to_string(),
            name: name.clone(),
            kind,
        })
    }

    pub fn can_perform(
        &self,
        schema: &str,
        name: &str,
        explicit_kind: Option<ObjectKind>,
        action: ObjectAction,
    ) -> bool {
        let kind = explicit_kind.or_else(|| self.resolved_object_kind(schema, name));
        object_allows(self.info.engine, kind, action)
    }

    pub fn can_perform_on_selected(&self, action: ObjectAction) -> bool {
        let Some(name) = self.selected_table.as_deref() else {
            return false;
        };
        let schema = self.object_schema();
        self.can_perform(schema, name, self.selected_kind, action)
    }

    /// Whether the sidebar row (schema, name, kind) is the selected object.
    pub fn is_sidebar_row_selected(&self, schema: &str, name: &str, kind: ObjectKind) -> bool {
        let inferred = if self.selected_kind.is_none() {
            self.infer_object_kind(schema, name)
        } else {
            None
        };
        sidebar_row_matches_selection(
            self.object_schema(),
            self.selected_table.as_deref(),
            self.selected_kind,
            inferred,
            schema,
            name,
            kind,
        )
    }

    pub fn selected_object(&self) -> Option<&DatabaseObject> {
        let name = self.selected_table.as_deref()?;
        let schema = self.object_schema();
        if let Some(kind) = self.selected_kind {
            if let Some(obj) = self.find_object_of_kind(schema, name, kind) {
                return Some(obj);
            }
        }
        self.find_object(schema, name)
    }

    pub fn is_selected_routine(&self) -> bool {
        let kind = self
            .selected_kind
            .or_else(|| self.selected_object().map(|o| o.kind));
        matches!(
            kind,
            Some(ace_driver::meta::ObjectKind::Function | ace_driver::meta::ObjectKind::Procedure)
        )
    }
}
