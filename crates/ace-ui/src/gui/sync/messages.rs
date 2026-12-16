//! Sync UI message helpers (stats, badges, notes, errors).

use crate::i18n::{t, t_str, tf, Msg};
use ace_core::AceError;
use ace_sync::{Commit, Error as SyncError, Mode, Note, Outcome, TablePlan};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{v_flex, Icon};
use gpui_kit::*;
use crate::gui::theme::Palette;

pub(super) fn stat_card(
    label: impl Into<SharedString>,
    value: String,
    value_color: Rgba,
    p: Palette,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w(px(110.))
        .px(px(12.))
        .py(px(10.))
        .gap(px(4.))
        .rounded(px(8.))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.border)
        .child(
            div()
                .text_size(px(11.))
                .text_color(p.text_muted)
                .child(label.into()),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(value_color)
                .child(value),
        )
        .into_any_element()
}

pub(super) fn table_status_badge(tp: &TablePlan, mode: Mode, p: Palette) -> AnyElement {
    if tp.blocked.is_some() {
        return div()
            .px(px(6.))
            .py(px(1.))
            .rounded(px(4.))
            .bg(p.danger_subtle)
            .text_size(px(10.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.danger)
            .flex_shrink_0()
            .child(t(Msg::SyncSkipped))
            .into_any_element();
    }
    if let Some(c) = &tp.counts {
        if c.insert > 0 || (mode == Mode::Merge && c.update > 0) {
            let text = if mode == Mode::Merge && c.update > 0 {
                format!("+{} ~{}", c.insert, c.update)
            } else {
                format!("+{}", c.insert)
            };
            return div()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(4.))
                .bg(p.accent_subtle)
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .flex_shrink_0()
                .child(text)
                .into_any_element();
        }
        return Icon::new(Lucide::Check)
            .size(px(12.))
            .text_color(p.success)
            .into_any_element();
    }
    let selected_ddl = tp.selected_count();
    if selected_ddl > 0 {
        return div()
            .px(px(6.))
            .py(px(1.))
            .rounded(px(4.))
            .bg(p.accent_subtle)
            .text_size(px(10.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.accent)
            .flex_shrink_0()
            .child(tf(
                Msg::SyncDdlCountBadge,
                &[("count", &selected_ddl.to_string())],
            ))
            .into_any_element();
    }
    if !tp.notes.is_empty() {
        return Icon::new(Lucide::Info)
            .size(px(12.))
            .text_color(p.warning)
            .into_any_element();
    }
    Icon::new(Lucide::Check)
        .size(px(12.))
        .text_color(p.success)
        .into_any_element()
}

pub(crate) fn sync_note(note: &Note) -> String {
    let message = match note {
        Note::ColumnMissing(column) => {
            return tf(Msg::SyncNoteColumnMissing, &[("column", column)])
        }
        Note::ColumnDefinition(column) => {
            return tf(Msg::SyncNoteColumnDefinition, &[("column", column)])
        }
        Note::ColumnType { column, definition } => {
            return tf(
                Msg::SyncNoteColumnType,
                &[("column", column), ("definition", definition)],
            )
        }
        Note::ColumnValue(column) => return tf(Msg::SyncNoteColumnValue, &[("column", column)]),
        Note::TargetTableChanged(table) => {
            return tf(Msg::SyncNoteTargetTableChanged, &[("table", table)])
        }
        Note::SelectRequiredChanges(object) => {
            return tf(Msg::SyncNoteSelectRequired, &[("object", object)])
        }
        Note::Other(text) => return text.clone(),
        Note::TableMissing => Msg::SyncNoteTableMissing,
        Note::InnoDbRequired => Msg::SyncNoteInnoDb,
        Note::SqliteOnConflict => Msg::SyncNoteSqliteOnConflict,
        Note::ColumnsDiffer => Msg::SyncNoteColumnsDiffer,
        Note::OracleColumnOptions => Msg::SyncNoteOracleColumnOptions,
        Note::NoUniqueKey => Msg::SyncNoteUniqueKey,
        Note::MysqlCharacterKeys => Msg::SyncNoteMySqlCharacterKeys,
        Note::OracleCharacterKeys => Msg::SyncNoteOracleCharacterKeys,
        Note::OracleCollation => Msg::SyncNoteOracleCollation,
        Note::PostgresCollation => Msg::SyncNotePostgresCollation,
        Note::KeyMissingRows => Msg::SyncNoteKeyMissingRows,
        Note::KeyOrder => Msg::SyncNoteKeyOrder,
        Note::KeyNull => Msg::SyncNoteKeyNull,
        Note::KeyValue => Msg::SyncNoteKeyValue,
        Note::CircularForeignKeys => Msg::SyncNoteCircularForeignKeys,
        Note::InsertTrigger => Msg::SyncNoteInsertTrigger,
        Note::UpdateTrigger => Msg::SyncNoteUpdateTrigger,
        Note::IdentityInsert => Msg::SyncNoteIdentityInsert,
        Note::IdentityUpdate => Msg::SyncNoteIdentityUpdate,
        Note::NoWritableColumns => Msg::SyncNoteNoWritableColumns,
        Note::CascadingUpdate => Msg::SyncNoteCascadingUpdate,
        Note::GeneratedOnly => Msg::SyncNoteGeneratedOnly,
        Note::BaseTable => Msg::SyncNoteBaseTable,
        Note::TableFeatures => Msg::SyncNoteTableFeatures,
        Note::TableOrQuoting => Msg::SyncNoteTableOrQuoting,
        Note::TableOptions => Msg::SyncNoteTableOptions,
        Note::SourceDefinition => Msg::SyncNoteSourceDefinition,
        Note::SourceIndex => Msg::SyncNoteSourceIndex,
        Note::TableDefaults => Msg::SyncNoteTableDefaults,
        Note::IncompleteColumn => Msg::SyncNoteIncompleteColumn,
        Note::ColumnChange => Msg::SyncNoteColumnChange,
        Note::SqliteNotNullColumn => Msg::SyncNoteSqliteNotNullColumn,
        Note::SpecialColumn => Msg::SyncNoteSpecialColumn,
        Note::IndexDefinition => Msg::SyncNoteIndexDefinition,
        Note::SqliteConstraints => Msg::SyncNoteSqliteConstraints,
        Note::ForeignKey => Msg::SyncNoteForeignKey,
        Note::TargetForeignKey => Msg::SyncNoteTargetForeignKey,
        Note::SameEngineRequired => Msg::SyncNoteSameEngine,
        Note::SameEndpoint => Msg::SyncNoteSameEndpoint,
        Note::TargetChanged => Msg::SyncNoteTargetChanged,
        Note::TargetSqlModeChanged => Msg::SyncNoteTargetSqlModeChanged,
        Note::TableJustChanged => Msg::SyncNoteTableJustChanged,
    };
    t_str(message).to_string()
}

pub(crate) fn sync_error(error: &SyncError) -> String {
    let failure = match error {
        SyncError::Note(note) => return sync_note(note),
        SyncError::Database(AceError::Cancelled) => return t_str(Msg::SyncCancelled).to_string(),
        SyncError::Database(error) => return error.to_string(),
        SyncError::Apply(failure) => failure,
    };
    let outcome = match &failure.outcome {
        Outcome::Stopped => None,
        Outcome::RolledBack(Commit::Batch) => {
            Some(t_str(Msg::SyncOutcomeBatchRolledBack).to_string())
        }
        Outcome::RolledBack(Commit::Table) => {
            Some(t_str(Msg::SyncOutcomeTableRolledBack).to_string())
        }
        Outcome::NotApplied(Commit::Batch) => {
            Some(t_str(Msg::SyncOutcomeBatchNotApplied).to_string())
        }
        Outcome::NotApplied(Commit::Table) => {
            Some(t_str(Msg::SyncOutcomeTableNotApplied).to_string())
        }
        Outcome::Unknown => Some(t_str(Msg::SyncOutcomeUnknown).to_string()),
        Outcome::RollbackFailed(error) => Some(tf(
            Msg::SyncOutcomeRollbackFailed,
            &[("error", &error.to_string())],
        )),
    };
    let outcome = match (&failure.key, outcome) {
        (Some(key), Some(outcome)) => format!(" ({key}; {outcome})"),
        (None, Some(outcome)) => format!(" ({outcome})"),
        _ => String::new(),
    };
    tf(
        Msg::SyncApplyFailure,
        &[
            ("applied", &failure.applied.to_string()),
            ("outcome", &outcome),
            ("table", &failure.table),
            ("cause", &sync_error(&failure.cause)),
        ],
    )
}
