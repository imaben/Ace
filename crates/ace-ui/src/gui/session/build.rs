//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::console::ConsoleLog;
use crate::gui::data_grid::{AceGridDelegate, QueryGridAction};
use crate::gui::root::{
    new_input, query_editor_placeholder,
    AceApp,
};
use crate::gui::runtime::{
    fetch_database_columns, relation_table_names,
    tokio_rt,
};
use crate::gui::sql_complete::{SchemaCatalog, SqlCompletionProvider};
use crate::gui::sql_highlight::sql_highlighter_factory;
use crate::gui::state::{
    LoadingTracker, QueryDrawerTab,
    WorkspaceSession,
};
use crate::i18n::{filter_ops_localized, t, Msg};
use crate::views::MainViewTab;
use ace_core::ConnectionInfo;
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::component::IndexPath;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn build_workspace_session(
        &mut self,
        tab_id: Uuid,
        info: ConnectionInfo,
        bundle: crate::gui::runtime::ConnectedBundle,
        console: ConsoleLog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> WorkspaceSession {
        let db_items: Vec<SharedString> =
            bundle.databases.iter().cloned().map(Into::into).collect();
        let selected_db_ix = bundle
            .databases
            .iter()
            .position(|d| d == &bundle.current_db)
            .map(IndexPath::new);
        let db_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(db_items), selected_db_ix, window, cx)
                .searchable(true)
        });

        let filter_cols: Vec<SharedString> = vec![t(Msg::CustomWhere)];
        let filter_col_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(filter_cols),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
            .searchable(true)
        });
        let filter_ops: Vec<SharedString> = filter_ops_localized()
            .into_iter()
            .map(|(l, _)| l.into())
            .collect();
        let filter_op_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(filter_ops),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });

        let content_filter_value = new_input(window, cx, "", t(Msg::FilterValuePlaceholder), false);

        let cell_edit_input = new_input(window, cx, "", t(Msg::EditSelectedCell), false);

        let query_cell_edit_input = new_input(window, cx, "", t(Msg::EditCell), false);

        let content_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::NoRows), true).with_row_multi_select(),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
            .sortable(true)
            .row_header(false)
        });

        let structure_table = cx.new(|cx| {
            TableState::new(AceGridDelegate::new(t(Msg::NoColumns), false), window, cx)
                .row_selectable(true)
                .col_resizable(true)
        });

        let index_table = cx.new(|cx| {
            TableState::new(AceGridDelegate::new(t(Msg::NoIndexes), false), window, cx)
                .row_selectable(true)
                .col_resizable(true)
        });

        let relation_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::NoForeignKeys), false),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
        });

        let trigger_table = cx.new(|cx| {
            TableState::new(AceGridDelegate::new(t(Msg::NoTriggers), false), window, cx)
                .row_selectable(true)
                .col_resizable(true)
        });

        let query_result_table = cx.new(|cx| {
            TableState::new(
                AceGridDelegate::new(t(Msg::RunQueryToSeeResults), false).with_row_multi_select(),
                window,
                cx,
            )
            .row_selectable(true)
            .col_resizable(true)
            .row_header(false)
        });

        let object_filter = new_input(window, cx, "", t(Msg::FilterTables), false);
        let console_filter = new_input(window, cx, "", t(Msg::FilterConsole), false);
        let schema_catalog = SchemaCatalog::new();
        schema_catalog.set_databases(bundle.databases.clone());
        schema_catalog.set_schemas(bundle.schemas.clone());
        if bundle.query_schema == bundle.current_schema {
            schema_catalog.set_objects(
                bundle.current_db.clone(),
                bundle.query_schema.clone(),
                &bundle.objects,
            );
        } else {
            schema_catalog.set_objects(
                bundle.current_db.clone(),
                bundle.query_schema.clone(),
                &[],
            );
            schema_catalog.set_schema_tables(&bundle.current_schema, &bundle.objects);
        }

        // Silently load all column definitions for SQL autocomplete in the background
        {
            let raw_conn = bundle.raw_conn.clone();
            let engine = info.engine;
            let db_for_cols = bundle.current_schema.clone();
            let tbl_names = relation_table_names(&bundle.objects);
            let catalog_bg = schema_catalog.clone();
            tokio_rt().spawn(async move {
                let cols =
                    fetch_database_columns(&raw_conn, engine, &db_for_cols, &tbl_names).await;
                catalog_bg.set_schema_columns(&db_for_cols, cols);
            });
        }

        let provider_catalog = schema_catalog.clone();
        let query_editor = cx.new(|cx| {
            let mut ed = EditorState::new(window, cx)
                .language("sql")
                .placeholder(query_editor_placeholder());
            ed.set_highlighter_factory(sql_highlighter_factory(), cx);
            ed.lsp_mut().completion_provider =
                Some(Rc::new(SqlCompletionProvider::new(provider_catalog)));
            ed
        });

        let query_draft_key = self.query_draft_key_for(tab_id, &info);
        let mut session = WorkspaceSession {
            info,
            conn: bundle.conn,
            raw_conn: bundle.raw_conn,
            schema_catalog,
            ddl_catalog: bundle.ddl_catalog,
            server_info: bundle.server_info,
            console,
            console_open: false,
            console_filter,
            databases: bundle.databases,
            current_db: bundle.current_db,
            current_schema: bundle.current_schema,
            query_schema: bundle.query_schema,
            schemas: bundle.schemas,
            schema_objects: bundle.schema_objects,
            expanded_schemas: bundle.expanded_schemas,
            collapsed_sidebar_groups: HashSet::new(),
            db_select,
            objects: bundle.objects,
            object_filter,
            object_list_scroll: UniformListScrollHandle::new(),
            search_matches: HashMap::new(),
            search_query: String::new(),
            search_seq: 0,
            selected_table: None,
            selected_kind: None,
            main_tab: MainViewTab::Content,
            table_meta: None,
            triggers: Vec::new(),
            structure_table,
            index_table,
            relation_table,
            trigger_table,
            selected_structure_row: None,
            selected_index_row: None,
            selected_relation_row: None,
            selected_trigger_row: None,
            content_table,
            content_columns: Vec::new(),
            content_raw: None,
            row_count: None,
            row_count_is_estimate: false,
            page_offset: 0,
            page_size: ace_store::load_settings()
                .unwrap_or_default()
                .table
                .page_size(),
            sort_column: None,
            sort_desc: false,
            where_clause: None,
            filter_col_select,
            filter_op_select,
            content_filter_value,
            selected_cell: None,
            cell_edit_input,
            table_comment_input: new_input(window, cx, "", t(Msg::TableComment), false),
            query_draft_key,
            query_editor,
            query_results: Vec::new(),
            query_source_sqls: Vec::new(),
            query_result_origins: Vec::new(),
            active_result_idx: 0,
            query_result_table,
            query_message: String::new(),
            query_error: None,
            query_cancel: None,
            query_drawer: QueryDrawerTab::History,
            query_drawer_open: false,
            query_cell_edit_input,
            query_edit: None,
            query_edit_meta: None,
            query_edit_ignore_blur: false,
            status: bundle.status,
            loading: LoadingTracker::default(),
            table_load_seq: 0,
            objects_load_seq: 0,
            schema_load_seqs: HashMap::new(),
            active_cancel: None,
            subscriptions: Vec::new(),
        };
        Self::bind_workspace_session(tab_id, &mut session, window, cx);
        session
    }

    pub(crate) fn bind_workspace_session(
        tab_id: Uuid,
        session: &mut WorkspaceSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut subscriptions = Vec::new();
        let weak_self = cx.entity().downgrade();
        let on_sort: crate::gui::data_grid::SortHandler = Rc::new(move |col, sort, window, cx| {
            let _ = weak_self.update(cx, |this, cx| {
                this.apply_content_sort(col, sort, window, cx);
            });
        });

        let supports_mutations = session.supports_gui_mutations();
        let content_cell_click = {
            let weak_self = cx.entity().downgrade();
            Rc::new(move |row, col, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| {
                    this.on_select_content_cell(row, col, window, cx);
                });
            })
        };
        let content_cell_double = {
            let weak_self = cx.entity().downgrade();
            Rc::new(move |row, col, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| {
                    this.on_select_content_cell(row, col, window, cx);
                    this.open_selected_cell_editor(window, cx);
                });
            })
        };
        let content_grid_action = {
            let weak_self = cx.entity().downgrade();
            Rc::new(move |action, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| match action {
                    QueryGridAction::SelectAll => this.select_all_content_rows(window, cx),
                    QueryGridAction::DeleteSelected => this.request_delete_content_rows(window, cx),
                    QueryGridAction::EditSelectedRows => this.open_edit_row_modal(window, cx),
                });
            })
        };
        session.content_table.update(cx, |table, _| {
            let delegate = table.delegate_mut();
            delegate.set_allow_row_edit(true);
            delegate.set_on_sort(on_sort);
            delegate.set_on_cell_click(content_cell_click);
            delegate.set_on_cell_double_click(content_cell_double);
            delegate.set_on_grid_action(content_grid_action, supports_mutations);
        });

        let query_edit_handler = {
            let weak_self = cx.entity().downgrade();
            Rc::new(move |row, col, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| {
                    this.begin_query_cell_edit(row, col, window, cx);
                });
            })
        };
        let query_grid_action = {
            let weak_self = cx.entity().downgrade();
            Rc::new(move |action, window: &mut Window, cx: &mut App| {
                let _ = weak_self.update(cx, |this, cx| match action {
                    QueryGridAction::SelectAll => this.select_all_query_result_rows(window, cx),
                    QueryGridAction::DeleteSelected => {
                        this.request_delete_query_result_rows(window, cx)
                    }
                    QueryGridAction::EditSelectedRows => {}
                });
            })
        };
        session.query_result_table.update(cx, |table, _| {
            let delegate = table.delegate_mut();
            delegate.set_on_cell_double_click(query_edit_handler);
            delegate.set_on_grid_action(query_grid_action, supports_mutations);
        });

        let db_sub = cx.subscribe_in(
            &session.db_select,
            window,
            move |this, _, ev: &SelectEvent<SearchableVec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(db_name)) = ev {
                    this.switch_database(db_name.to_string(), window, cx);
                }
            },
        );
        subscriptions.push(db_sub);

        let filter_enter_sub = cx.subscribe_in(
            &session.content_filter_value,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.apply_content_filter(window, cx);
                }
            },
        );
        subscriptions.push(filter_enter_sub);

        let cell_enter_sub = cx.subscribe_in(
            &session.cell_edit_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.save_inline_cell_edit(false, window, cx);
                }
            },
        );
        subscriptions.push(cell_enter_sub);

        let query_cell_edit_sub = cx.subscribe_in(
            &session.query_cell_edit_input,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    this.commit_query_cell_edit(false, window, cx);
                }
                InputEvent::Blur => {
                    this.commit_query_cell_edit(false, window, cx);
                }
                _ => {}
            },
        );
        subscriptions.push(query_cell_edit_sub);

        let content_sub = cx.subscribe_in(
            &session.content_table,
            window,
            move |this, _, ev: &TableEvent, window, cx| match ev {
                TableEvent::SelectRow(r) => this.on_content_row_click(*r, window, cx),
                TableEvent::RightClickedRow(Some(r)) => this.on_content_right_click(*r, window, cx),
                _ => {}
            },
        );
        subscriptions.push(content_sub);

        let struct_sub = cx.subscribe_in(
            &session.structure_table,
            window,
            move |this, _, ev: &TableEvent, window, cx| match ev {
                TableEvent::SelectRow(r) => {
                    if let Some(s) = this.session_by_tab_mut(tab_id) {
                        s.selected_structure_row = Some(*r);
                    }
                    cx.notify();
                }
                TableEvent::DoubleClickedRow(r) => {
                    if let Some(s) = this.session_by_tab_mut(tab_id) {
                        s.selected_structure_row = Some(*r);
                    }
                    this.open_edit_selected_column_modal(window, cx);
                }
                _ => {}
            },
        );
        subscriptions.push(struct_sub);

        let idx_sub = cx.subscribe_in(
            &session.index_table,
            window,
            move |this, _, ev: &TableEvent, _window, cx| {
                if let TableEvent::SelectRow(r) = ev {
                    if let Some(s) = this.session_by_tab_mut(tab_id) {
                        s.selected_index_row = Some(*r);
                    }
                    cx.notify();
                }
            },
        );
        subscriptions.push(idx_sub);

        let rel_sub = cx.subscribe_in(
            &session.relation_table,
            window,
            move |this, _, ev: &TableEvent, _window, cx| {
                if let TableEvent::SelectRow(r) = ev {
                    if let Some(s) = this.session_by_tab_mut(tab_id) {
                        s.selected_relation_row = Some(*r);
                    }
                    cx.notify();
                }
            },
        );
        subscriptions.push(rel_sub);

        let trg_sub = cx.subscribe_in(
            &session.trigger_table,
            window,
            move |this, _, ev: &TableEvent, _window, cx| {
                if let TableEvent::SelectRow(r) = ev {
                    if let Some(s) = this.session_by_tab_mut(tab_id) {
                        s.selected_trigger_row = Some(*r);
                    }
                    cx.notify();
                }
            },
        );
        subscriptions.push(trg_sub);

        let qres_sub = cx.subscribe_in(
            &session.query_result_table,
            window,
            move |this, _, ev: &TableEvent, window, cx| match ev {
                TableEvent::SelectRow(r) => this.on_query_result_row_click(*r, window, cx),
                TableEvent::RightClickedRow(Some(r)) => {
                    this.on_query_result_right_click(*r, window, cx)
                }
                _ => {}
            },
        );
        subscriptions.push(qres_sub);

        subscriptions.push(cx.subscribe_in(
            &session.object_filter,
            window,
            move |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.schedule_schema_search(tab_id, window, cx);
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &session.console_filter,
            window,
            |_this, _, ev: &InputEvent, _w, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        let qed_sub = cx.subscribe_in(
            &session.query_editor,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.schedule_save_query_drafts(window, cx);
                }
                if matches!(
                    ev,
                    InputEvent::PressEnter {
                        secondary: true,
                        ..
                    }
                ) {
                    this.run_custom_query(true, window, cx);
                }
            },
        );
        subscriptions.push(qed_sub);
        session.subscriptions = subscriptions;
    }
}
