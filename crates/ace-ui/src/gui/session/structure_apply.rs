//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::{
    set_input_val,
    AceApp,
};
use crate::gui::runtime::{
    index_rows, relation_rows, structure_column_rows, trigger_rows,
};
use crate::gui::sql_complete::ColumnHint;
use crate::gui::state::WorkspaceSession;
use ace_driver::meta::{TableMeta, TriggerMeta};
use gpui_kit::*;

// ─── Content Pagination, Sort, Filter, Cell Edit & Row Ops ──────────────
pub(crate) fn apply_structure_to_session(
    session: &mut WorkspaceSession,
    meta: TableMeta,
    triggers: Vec<TriggerMeta>,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    let (sc, sr) = structure_column_rows(&meta.columns);
    session.structure_table.update(cx, |t, cx| {
        t.clear_selection(cx);
        t.delegate_mut().set_data(sc, sr, None, false);
        t.refresh(cx);
    });
    let (ic, ir) = index_rows(&meta.indexes);
    session.index_table.update(cx, |t, cx| {
        t.clear_selection(cx);
        t.delegate_mut().set_data(ic, ir, None, false);
        t.refresh(cx);
    });
    let (rc, rr) = relation_rows(&meta.foreign_keys);
    session.relation_table.update(cx, |t, cx| {
        t.clear_selection(cx);
        t.delegate_mut().set_data(rc, rr, None, false);
        t.refresh(cx);
    });
    let (tc, tr) = trigger_rows(&triggers);
    session.trigger_table.update(cx, |t, cx| {
        t.clear_selection(cx);
        t.delegate_mut().set_data(tc, tr, None, false);
        t.refresh(cx);
    });
    let comment = meta.comment.clone().unwrap_or_default();
    let comment_in = session.table_comment_input.clone();
    set_input_val(&comment_in, comment, window, cx);
    let col_hints: Vec<ColumnHint> = meta.columns.iter().map(ColumnHint::from).collect();
    let schema_key = if meta.database.is_empty() {
        session.object_schema().to_string()
    } else {
        meta.database.clone()
    };
    session
        .schema_catalog
        .set_table_columns(&schema_key, &meta.name, col_hints);
    session.table_meta = Some(meta);
    session.triggers = triggers;
}
