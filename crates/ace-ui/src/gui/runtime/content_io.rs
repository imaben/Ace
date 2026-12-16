//! Runtime fragment.

use crate::gui::data_grid::GridCell;
use crate::gui::state::EntireTableExport;
use crate::i18n::{tf, Msg};
use ace_core::{
    AceError, AceResult,
};
use ace_driver::dialect::Dialect;
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::result::QueryResult;
use ace_driver::Connection;
use ace_io::{AtomicExport, ExportFormat};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use super::paths::expand_home;

pub struct TablePageData {
    pub columns: Vec<String>,
    pub cells: Vec<Vec<GridCell>>,
    pub raw_result: QueryResult,
    pub total_count: Option<u64>,
}

pub async fn fetch_table_page(
    conn: &Arc<dyn Connection>,
    database: &str,
    table: &str,
    limit: usize,
    offset: usize,
    order_by: Option<&str>,
    where_clause: Option<&str>,
    cancel: CancelToken,
) -> AceResult<TablePageData> {
    let raw_result = if limit == 0 {
        let mut sql = conn.dialect().select_all_sql(database, table, where_clause);
        if let Some(order) = order_by.filter(|order| !order.trim().is_empty()) {
            sql.push_str(" ORDER BY ");
            sql.push_str(order);
        }
        conn.execute(&sql, QueryOptions::default(), cancel.child())
            .await?
    } else {
        conn.fetch_page(
            database,
            table,
            where_clause,
            order_by,
            limit,
            offset,
            cancel.child(),
        )
        .await?
    };
    // A short page determines the exact end without scanning the whole table.
    // An empty page after a nonzero offset only gives an upper bound.
    let loaded = raw_result.rows.len();
    let total_count = if limit == 0 || (loaded < limit && (offset == 0 || loaded > 0)) {
        Some(offset.saturating_add(loaded) as u64)
    } else {
        None
    };
    let columns: Vec<String> = raw_result.columns.iter().map(|c| c.name.clone()).collect();
    let cells: Vec<Vec<GridCell>> = raw_result
        .rows
        .iter()
        .map(|r| r.iter().map(GridCell::from_value).collect())
        .collect();
    Ok(TablePageData {
        columns,
        cells,
        raw_result,
        total_count,
    })
}

pub(super) const EXPORT_TABLE_PAGE_SIZE: usize = 1000;

pub async fn export_table(
    conn: &Arc<dyn Connection>,
    path: &str,
    spec: EntireTableExport,
    format: ExportFormat,
    cancel: CancelToken,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> AceResult<u64> {
    let path = PathBuf::from(expand_home(path));
    let mut writer = None;
    let mut offset = 0usize;
    loop {
        if cancel.is_cancelled() {
            return Err(AceError::Cancelled);
        }
        let page = conn
            .fetch_page(
                &spec.database,
                &spec.table,
                spec.where_clause.as_deref(),
                spec.order_by.as_deref(),
                EXPORT_TABLE_PAGE_SIZE,
                offset,
                cancel.child(),
            )
            .await?;
        let rows = page.rows.len();
        let end = rows < EXPORT_TABLE_PAGE_SIZE || format == ExportFormat::Dot;
        let path = path.clone();
        let table = spec.table.clone();
        let dialect = conn.dialect();
        let cancel = cancel.child();
        (writer, offset) = tokio::task::spawn_blocking(move || {
            let mut output = match writer {
                Some(output) => output,
                None => AtomicExport::new(&path, page.columns, Some(&table), dialect, format)?,
            };
            output.write_page(&page.rows, &cancel, |_| {})?;
            if end {
                return Ok::<_, AceError>((None, output.finish(&cancel)? as usize));
            }
            Ok((Some(output), offset + rows))
        })
        .await
        .map_err(|error| AceError::Io(error.to_string()))??;
        on_progress(offset as u64, spec.total_count);
        if end {
            return Ok(offset as u64);
        }
    }
}


pub async fn export_data_with_progress(
    path: &str,
    result: QueryResult,
    table: Option<String>,
    dialect: Arc<dyn Dialect>,
    format: ExportFormat,
    cancel: CancelToken,
    mut on_progress: impl FnMut(u64, Option<u64>) + Send + 'static,
) -> AceResult<u64> {
    let path = PathBuf::from(expand_home(path));
    tokio::task::spawn_blocking(move || {
        let total = Some(result.rows.len() as u64);
        let mut writer =
            AtomicExport::new(&path, result.columns, table.as_deref(), dialect, format)?;
        writer.write_page(&result.rows, &cancel, |done| on_progress(done, total))?;
        writer.finish(&cancel)
    })
    .await
    .map_err(|e| AceError::Io(e.to_string()))?
}

pub async fn import_sql_file(conn: &Arc<dyn Connection>, path: &str) -> AceResult<(usize, u64)> {
    let path_str = expand_home(path);
    let content = tokio::fs::read_to_string(&path_str).await.map_err(|e| {
        AceError::Io(tf(
            Msg::FailedToReadPath,
            &[("path", &path_str), ("error", &e.to_string())],
        ))
    })?;
    let statements: Vec<String> = ace_sql::split_statements(&content)
        .into_iter()
        .map(|s| s.sql)
        .filter(|s| !s.trim().is_empty())
        .collect();
    let started = Instant::now();
    let mut executed = 0usize;
    for stmt in &statements {
        conn.execute(stmt, QueryOptions::default(), CancelToken::new())
            .await?;
        executed += 1;
    }
    Ok((executed, started.elapsed().as_millis() as u64))
}

