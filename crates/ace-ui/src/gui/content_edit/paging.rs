//! Content paging, sort, and filter.

use crate::gui::root::{read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    fetch_table_page, tokio_rt,
};
use crate::gui::state::{
    LoadingScope,
    ObjectAction,
    WorkspaceSession,
};
use crate::i18n::{filter_op_by_label, is_custom_where, t_str, tf, Msg};
use ace_driver::query::CancelToken;
use ace_sql::{
    FilterNode, FilterOp,
};
use gpui_kit::component::table::ColumnSort;
use gpui_kit::*;


impl AceApp {
    pub(crate) fn order_clause(session: &WorkspaceSession) -> Option<String> {
        let col = session.sort_column.as_ref()?;
        let dir = if session.sort_desc { "DESC" } else { "ASC" };
        Some(format!("{} {dir}", session.conn.dialect().quote_ident(col)))
    }

    pub(crate) fn load_content_page(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page_size = ace_store::load_settings()
            .unwrap_or_default()
            .table
            .page_size();
        let tab_id = self.active_tab().id;
        let Some(s) = self.active_tab_mut().session.as_mut() else {
            return;
        };
        if !s.can_perform_on_selected(ObjectAction::BrowseData) {
            return;
        }
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let conn = s.conn.clone();
        let expected_conn_id = conn.id();
        let db = s.object_schema().to_string();
        let expected_schema = db.clone();
        let expected_table = table.clone();
        let expected_kind = s.selected_kind;
        let offset = if page_size == 0 || page_size != s.page_size {
            0
        } else {
            offset
        };
        s.page_size = page_size;
        let limit = page_size;
        let order = Self::order_clause(s);
        let where_clause = s.where_clause.clone();
        let sort_col = s.sort_column.clone();
        let sort_desc = s.sort_desc;
        s.table_load_seq = s.table_load_seq.wrapping_add(1);
        let seq = s.table_load_seq;
        if let Some(prev) = s.active_cancel.take() {
            prev.cancel();
        }
        let cancel = CancelToken::new();
        s.active_cancel = Some(cancel.child());
        s.loading
            .begin(LoadingScope::Content, t_str(Msg::LoadingRows));
        s.selected_cell = None;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let res = tokio_rt()
                .spawn(async move {
                    fetch_table_page(
                        &conn,
                        &db,
                        &table,
                        limit,
                        offset,
                        order.as_deref(),
                        where_clause.as_deref(),
                        cancel,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ace_core::AceError::Query(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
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
                    s.page_offset = offset;
                    match res {
                        Ok(page) => {
                            let loaded = page.cells.len();
                            s.content_columns = page.columns.clone();
                            s.update_page_row_count(page.total_count, page.cells.len(), offset);
                            s.content_raw = Some(page.raw_result);
                            s.content_table.update(cx, |t, cx| {
                                t.clear_selection(cx);
                                t.delegate_mut().set_data(
                                    page.columns,
                                    page.cells,
                                    sort_col.as_deref(),
                                    sort_desc,
                                );
                                t.refresh(cx);
                            });
                            let start = if loaded == 0 { 0 } else { offset + 1 };
                            let end = offset + loaded;
                            let table_name = s.selected_table.clone().unwrap_or_else(|| "?".into());
                            s.status = tf(
                                Msg::TableRowsRange,
                                &[
                                    ("db", &s.current_db),
                                    ("table", &table_name),
                                    ("start", &start.to_string()),
                                    ("end", &end.to_string()),
                                    ("total", &s.row_count_label()),
                                ],
                            );
                        }
                        Err(ace_core::AceError::Cancelled) => {
                            s.status = t_str(Msg::QueryCancelled).to_string();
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

    pub(crate) fn apply_content_sort(
        &mut self,
        col: String,
        sort: ColumnSort,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            match sort {
                ColumnSort::Ascending => {
                    s.sort_column = Some(col);
                    s.sort_desc = false;
                }
                ColumnSort::Descending => {
                    s.sort_column = Some(col);
                    s.sort_desc = true;
                }
                ColumnSort::Default => {
                    s.sort_column = None;
                    s.sort_desc = false;
                }
            }
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn apply_content_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let col_choice = s
            .filter_col_select
            .read(cx)
            .selected_value()
            .map(|v| v.to_string())
            .unwrap_or_else(|| t_str(Msg::CustomWhere).to_string());
        let op_label = s
            .filter_op_select
            .read(cx)
            .selected_value()
            .map(|v| v.to_string())
            .unwrap_or_else(|| "=".into());
        let raw_val = read_input_val(&s.content_filter_value, cx);
        let dialect = s.conn.dialect();

        let where_sql = if is_custom_where(&col_choice) {
            let trimmed = raw_val
                .trim()
                .trim_start_matches("WHERE")
                .trim_start_matches("where")
                .trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            let op = filter_op_by_label(&op_label);
            if op.needs_value() && raw_val.trim().is_empty() {
                None
            } else {
                let node = FilterNode::rule(
                    col_choice,
                    op,
                    if matches!(op, FilterOp::IsNull | FilterOp::IsNotNull) {
                        None
                    } else {
                        Some(raw_val)
                    },
                );
                let clause = node.to_where_clause_for_dialect(dialect.as_ref());
                if clause.is_empty() {
                    None
                } else {
                    Some(clause)
                }
            }
        };

        if let Some(s) = self.active_tab_mut().session.as_mut() {
            if s.where_clause != where_sql {
                s.clear_content_page(cx);
            }
            s.where_clause = where_sql;
            s.invalidate_row_count();
        }
        self.load_content_page(0, window, cx);
    }

    pub(crate) fn clear_content_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inp = self
            .active_tab()
            .session
            .as_ref()
            .map(|s| s.content_filter_value.clone());
        if let Some(inp) = inp {
            set_input_val(&inp, "", window, cx);
        }
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            if s.where_clause.is_some() {
                s.clear_content_page(cx);
            }
            s.where_clause = None;
            s.invalidate_row_count();
        }
        self.load_content_page(0, window, cx);
    }

}

pub(crate) fn content_row_range(offset: usize, loaded: usize, total: Option<u64>) -> String {
    let Some(total) = total else {
        return if loaded == 0 {
            t_str(Msg::NoRows).to_string()
        } else {
            tf(
                Msg::RowsRange,
                &[
                    ("start", &(offset + 1).to_string()),
                    ("end", &(offset + loaded).to_string()),
                ],
            )
        };
    };
    if loaded == 0 {
        return tf(Msg::RowsOfTotalZero, &[("total", &total.to_string())]);
    }
    tf(
        Msg::RowsOfTotal,
        &[
            ("start", &(offset + 1).to_string()),
            ("end", &(offset + loaded).to_string()),
            ("total", &total.to_string()),
        ],
    )
}

pub(crate) fn has_next_content_page(
    offset: usize,
    loaded: usize,
    page_size: usize,
    total: Option<u64>,
) -> bool {
    loaded > 0
        && total.map_or(loaded >= page_size, |total| {
            ((offset + loaded) as u64) < total
        })
}


#[cfg(test)]
mod content_paging_tests {
    use super::has_next_content_page;

    #[test]
    fn a_full_page_can_advance_before_the_total_is_known() {
        assert!(has_next_content_page(100, 100, 100, None));
        assert!(!has_next_content_page(100, 50, 100, None));
        assert!(!has_next_content_page(200, 0, 100, None));
        assert!(!has_next_content_page(100, 100, 100, Some(200)));
        assert!(has_next_content_page(100, 100, 100, Some(201)));
    }
}
