//! Modal dialogs and export job state.

use std::collections::HashMap;
use crate::gui::data_grid::{AceGridDelegate, GridCell};
use crate::gui::ddl_form::SelectOption;
use crate::gui::field_editors::{FieldEditorMode, ImageStorageKind};
use ace_core::{EngineKind};
use ace_driver::meta::{ObjectKind, ProcessInfo, UserPrivilege};
use ace_driver::result::QueryResult;
use ace_io::ExportFormat;
use ace_sql::{CellWriteValue, ColumnSpec};
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::select::{SearchableVec, SelectState};
use gpui_kit::component::table::TableState;
use gpui_kit::*;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerToolsTab {
    Processes,
    Variables,
    Users,
    ServerInfo,
}

/// In-progress in-place edit of a Query-tab result cell.
#[derive(Debug, Clone)]
pub struct QueryCellEdit {
    pub row: usize,
    pub col: usize,
    pub original: GridCell,
}

/// Draft values waiting to be turned into a confirmation dialog.
#[derive(Clone)]
pub struct PendingQueryUpdate {
    pub edit: QueryCellEdit,
    pub new_val: String,
    pub set_null: bool,
}

/// Where a confirmed row DELETE should refresh after it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowDeleteTarget {
    QueryResult,
    Content,
}

/// Selected result rows waiting to be turned into a DELETE confirmation.
#[derive(Clone)]
pub struct PendingQueryDelete {
    pub row_indexes: Vec<usize>,
    pub target: RowDeleteTarget,
}

pub enum ConfirmAction {
    DeleteFavorite(Uuid),
    DropDatabase(String),
    DropTable {
        schema: String,
        table: String,
        kind: ObjectKind,
    },
    TruncateTable {
        schema: String,
        table: String,
        kind: ObjectKind,
    },
    DropColumn {
        table: String,
        column: String,
    },
    DropIndex {
        table: String,
        index: String,
        primary: bool,
        unique_constraint: bool,
    },
    DropForeignKey {
        table: String,
        constraint: String,
    },
    DropTrigger {
        table: String,
        trigger: String,
    },
    DeleteRow {
        table: String,
        row_ix: usize,
    },
    CloseWindow,
    QuitApp,
}

pub struct ExportJob {
    pub id: Uuid,
    pub cancel: ace_driver::CancelToken,
}

impl Drop for ExportJob {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExportProgress {
    pub done: u64,
    pub total: Option<u64>,
}

/// How to fetch every row of a selected table for export.
#[derive(Clone)]
pub struct EntireTableExport {
    pub database: String,
    pub table: String,
    pub where_clause: Option<String>,
    pub order_by: Option<String>,
    pub total_count: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexEditSubMode {
    HexEdit,
    HexDump,
    Base64,
    Utf8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonViewMode {
    Source,
    Tree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryEditFormat {
    Wkt,
    GeoJson,
}

pub struct FieldEditorState {
    pub row: usize,
    pub col: usize,
    pub column_name: String,
    pub column_type: Option<String>,
    pub mode: FieldEditorMode,
    pub is_null: bool,
    pub textarea: Entity<TextareaState>,
    pub json_view: JsonViewMode,
    pub raw_bytes: Vec<u8>,
    pub hex_view: HexEditSubMode,
    pub image_storage: ImageStorageKind,
    pub image_cache: Option<Arc<gpui_kit::Image>>,
    pub geom_format: GeometryEditFormat,
    pub geom_srid: Entity<InputState>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub return_to_row: Option<Box<RowEditorModalState>>,
}

pub struct RowEditorField {
    pub col_index: usize,
    pub name: String,
    pub data_type: String,
    pub primary_key: bool,
    pub nullable: bool,
    pub auto_increment: bool,
    pub editor_mode: FieldEditorMode,
    pub original: Option<CellWriteValue>,
    pub input: Entity<InputState>,
    pub rich_value: Option<CellWriteValue>,
    pub is_null: bool,
    pub modified: bool,
    pub initial_input_text: String,
    pub initial_is_null: bool,
}

pub struct RowEditorModalState {
    pub table: String,
    pub row_indexes: Vec<usize>,
    pub page_offset: usize,
    pub filter_input: Entity<InputState>,
    pub fields: Vec<RowEditorField>,
    pub show_sql_preview: bool,
    pub error: Option<String>,
}

pub enum ModalState {
    ConfirmSyncApply(Box<crate::gui::sync::SyncConfirmState>),
    Confirm {
        title: String,
        message: String,
        confirm_label: String,
        sql: Option<String>,
        action: ConfirmAction,
    },
    ConfirmQueryUpdate {
        sql: String,
        row: usize,
        col: usize,
        new_cell: GridCell,
        original: GridCell,
    },
    ConfirmQueryDelete {
        sql: String,
        row_indexes: Vec<usize>,
        target: RowDeleteTarget,
    },
    Notice {
        title: String,
        message: String,
        tone: NoticeTone,
    },
    FieldEditor(Box<FieldEditorState>),
    EditRow(Box<RowEditorModalState>),
    InsertRow {
        table: String,
        columns: Vec<String>,
        inputs: Vec<Entity<InputState>>,
        null_flags: Vec<bool>,
    },
    AddDatabase {
        engine_kind: EngineKind,
        name: Entity<InputState>,
        charset: Entity<SelectState<SearchableVec<SelectOption>>>,
        collation: Entity<SelectState<SearchableVec<SelectOption>>>,
    },
    AddTable {
        engine_kind: EngineKind,
        name: Entity<InputState>,
        engine: Entity<SelectState<SearchableVec<SelectOption>>>,
        charset: Entity<SelectState<SearchableVec<SelectOption>>>,
        collation: Entity<SelectState<SearchableVec<SelectOption>>>,
        comment: Entity<InputState>,
    },
    RenameTable {
        schema: String,
        old_name: String,
        kind: ObjectKind,
        new_name: Entity<InputState>,
    },
    DuplicateTable {
        schema: String,
        old_name: String,
        kind: ObjectKind,
        new_name: Entity<InputState>,
        copy_content: bool,
    },
    CreateTableSyntax {
        table: String,
        sql: String,
    },
    EditColumn {
        table: String,
        editing_old_name: Option<String>,
        original: Option<ColumnSpec>,
        engine_kind: EngineKind,
        name: Entity<InputState>,
        data_type: Entity<SelectState<SearchableVec<SelectOption>>>,
        custom_type: Entity<InputState>,
        length: Entity<InputState>,
        charset: Entity<SelectState<SearchableVec<SelectOption>>>,
        collation: Entity<SelectState<SearchableVec<SelectOption>>>,
        default_val: Entity<InputState>,
        comment: Entity<InputState>,
        nullable: bool,
        auto_increment: bool,
        unsigned: bool,
        zerofill: bool,
        on_update: bool,
        primary_key: bool,
    },
    AddIndex {
        table: String,
        name: Entity<InputState>,
        columns: Entity<InputState>,
        unique: bool,
    },
    AddForeignKey {
        table: String,
        name: Entity<InputState>,
        column: Entity<InputState>,
        ref_table: Entity<InputState>,
        ref_column: Entity<InputState>,
        on_update: Entity<InputState>,
        on_delete: Entity<InputState>,
    },
    AddTrigger {
        table: String,
        name: Entity<InputState>,
        timing: String, // BEFORE / AFTER
        event: String,  // INSERT / UPDATE / DELETE
        body: Entity<TextareaState>,
    },
    SaveQueryFavorite {
        name: Entity<InputState>,
        sql: String,
    },
    Export {
        source_label: String,
        table_name: Option<String>,
        result: QueryResult,
        path: Entity<InputState>,
        format: ExportFormat,
        status: Option<String>,
        export_entire_table: bool,
        entire_table: Option<EntireTableExport>,
        job: Option<ExportJob>,
        progress: Option<ExportProgress>,
    },
    ImportCsv(Box<crate::gui::csv_import::CsvImportDialog>),
    ImportSql {
        path: Entity<InputState>,
        running: bool,
        status: Option<String>,
    },
    FavoritesPlist {
        path: Entity<InputState>,
        status: Option<String>,
    },
    ServerTools {
        tab: ServerToolsTab,
        loading: bool,
        processes: Vec<ProcessInfo>,
        variables: Vec<(String, String)>,
        var_filter: Entity<InputState>,
        users: Vec<UserPrivilege>,
        proc_table: Entity<TableState<AceGridDelegate>>,
        var_table: Entity<TableState<AceGridDelegate>>,
        user_table: Entity<TableState<AceGridDelegate>>,
        selected_proc_row: Option<usize>,
        error: Option<String>,
    },
    FavoriteName {
        name: Entity<InputState>,
        action: crate::gui::favorites::NameAction,
        invalid: bool,
    },
    FavoriteSwitch(crate::gui::favorites::Switch),
    DeleteGroup {
        id: Uuid,
        destroy: bool,
    },
    Settings {
        limit_results: bool,
        table_row_limit: Option<Entity<InputState>>,
        error: Option<String>,
        saved: bool,
    },
}

pub fn sorted_variables(map: HashMap<String, String>) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = map.into_iter().collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}
