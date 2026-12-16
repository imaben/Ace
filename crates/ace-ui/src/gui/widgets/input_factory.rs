//! Input/select factories and localized placeholder helpers.

use crate::gui::data_grid::AceGridDelegate;
use crate::gui::ddl_form::{selected_index, SelectOption};
use crate::gui::root::AceApp;
use crate::gui::shortcuts::mod_shortcut;
use crate::gui::state::{ConnectionDraft, ConnectionFormInputs};
use crate::gui::theme::Palette;
use crate::i18n::{
    filter_op_by_label, filter_ops_localized, is_custom_where, t, t_str, tf, Msg,
};
use ace_core::EngineKind;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::select::{SearchableVec, SelectState};
use gpui_kit::component::table::TableState;
use gpui_kit::component::IndexPath;
use gpui_kit::*;

pub(crate) fn new_input(
    window: &mut Window,
    cx: &mut Context<AceApp>,
    value: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    masked: bool,
) -> Entity<InputState> {
    let value = value.into();
    let placeholder = placeholder.into();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx)
            .default_value(value)
            .placeholder(placeholder);
        if masked {
            s = s.masked(true);
        }
        s
    })
}

pub(crate) fn new_textarea(
    window: &mut Window,
    cx: &mut Context<AceApp>,
    value: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
) -> Entity<TextareaState> {
    let value = value.into();
    let placeholder = placeholder.into();
    cx.new(|cx| {
        TextareaState::new(window, cx)
            .default_value(value)
            .placeholder(placeholder)
    })
}

pub(crate) fn set_input_val(
    entity: &Entity<InputState>,
    value: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    let value = value.into();
    entity.update(cx, |s, cx| s.set_value(value, window, cx));
}

pub(crate) fn read_input_val(entity: &Entity<InputState>, cx: &App) -> String {
    entity.read(cx).value().to_string()
}

pub(crate) fn new_select(
    window: &mut Window,
    cx: &mut Context<AceApp>,
    items: Vec<SelectOption>,
    selected: Option<&str>,
    searchable: bool,
) -> Entity<SelectState<SearchableVec<SelectOption>>> {
    let ix = selected_index(&items, selected)
        .or(Some(0))
        .map(IndexPath::new);
    cx.new(|cx| {
        let mut s = SelectState::new(SearchableVec::new(items), ix, window, cx);
        if searchable {
            s = s.searchable(true);
        }
        s
    })
}

pub(crate) fn read_select(
    entity: &Entity<SelectState<SearchableVec<SelectOption>>>,
    cx: &App,
) -> String {
    entity
        .read(cx)
        .selected_value()
        .map(|v| v.to_string())
        .unwrap_or_default()
}

pub(crate) fn replace_select_items(
    entity: &Entity<SelectState<SearchableVec<SelectOption>>>,
    items: Vec<SelectOption>,
    selected: Option<&str>,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    let ix = selected_index(&items, selected)
        .or(Some(0))
        .map(IndexPath::new);
    entity.update(cx, |s, cx| {
        s.set_items(SearchableVec::new(items), window, cx);
        s.set_selected_index(ix, window, cx);
    });
}

pub(crate) fn set_input_placeholder(
    entity: &Entity<InputState>,
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    let placeholder = placeholder.into();
    entity.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
}

pub(crate) fn query_editor_placeholder() -> String {
    tf(
        Msg::WriteSqlPlaceholder,
        &[
            ("current", &mod_shortcut("Enter")),
            ("current_alt", &mod_shortcut("R")),
            ("all", &mod_shortcut("Shift+R")),
        ],
    )
}

pub(crate) fn set_grid_empty(
    table: &Entity<TableState<AceGridDelegate>>,
    label: SharedString,
    cx: &mut Context<AceApp>,
) {
    table.update(cx, |state, cx| {
        state.delegate_mut().set_empty_label(label);
        cx.notify();
    });
}

pub(crate) fn refresh_draft_placeholders(
    draft: &crate::gui::state::ConnectionDraft,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    let i = &draft.inputs;
    set_input_placeholder(&i.name, t(Msg::OptionalName), window, cx);
    set_input_placeholder(&i.password, t(Msg::Password), window, cx);
    let database_placeholder = if draft.engine == EngineKind::Oracle {
        Msg::OracleServiceName
    } else {
        Msg::Optional
    };
    set_input_placeholder(&i.database, t(database_placeholder), window, cx);
    set_input_placeholder(&i.ssh_host, t(Msg::SshHost), window, cx);
    set_input_placeholder(&i.ssh_user, t(Msg::SshUser), window, cx);
    set_input_placeholder(&i.ssh_password, t(Msg::SshPassword), window, cx);
    set_input_placeholder(&i.ssh_remote_socket, t(Msg::Optional), window, cx);
    set_input_placeholder(&i.ssl_key, t(Msg::OptionalClientKey), window, cx);
    set_input_placeholder(&i.ssl_cert, t(Msg::OptionalClientCert), window, cx);
    set_input_placeholder(&i.ssl_ca, t(Msg::OptionalCaCert), window, cx);
    set_input_placeholder(
        &i.timezone_fixed,
        t(Msg::TimezoneFixedPlaceholder),
        window,
        cx,
    );
    set_input_placeholder(&i.favorites_search, t(Msg::SearchFavorites), window, cx);
}

pub(crate) fn refresh_session_placeholders(
    session: &crate::gui::state::WorkspaceSession,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    set_input_placeholder(
        &session.content_filter_value,
        t(Msg::FilterValuePlaceholder),
        window,
        cx,
    );
    set_input_placeholder(
        &session.cell_edit_input,
        t(Msg::EditSelectedCell),
        window,
        cx,
    );
    set_input_placeholder(&session.query_cell_edit_input, t(Msg::EditCell), window, cx);
    set_input_placeholder(&session.object_filter, t(Msg::FilterTables), window, cx);
    set_input_placeholder(&session.console_filter, t(Msg::FilterConsole), window, cx);
    set_input_placeholder(
        &session.table_comment_input,
        t(Msg::TableComment),
        window,
        cx,
    );
    session.query_editor.update(cx, |ed, cx| {
        ed.set_placeholder(query_editor_placeholder(), window, cx);
    });

    let current_col = session
        .filter_col_select
        .read(cx)
        .selected_value()
        .map(|v| v.to_string());
    let columns = session.content_columns.clone();
    let mut filter_items: Vec<SharedString> = vec![t(Msg::CustomWhere)];
    filter_items.extend(columns.iter().cloned().map(Into::into));
    session.filter_col_select.update(cx, |sel, cx| {
        sel.set_items(SearchableVec::new(filter_items.clone()), window, cx);
        match current_col.as_deref() {
            None => sel.set_selected_index(Some(IndexPath::new(0)), window, cx),
            Some(label) if is_custom_where(label) => {
                sel.set_selected_index(Some(IndexPath::new(0)), window, cx)
            }
            Some(name) => {
                if let Some(idx) = columns.iter().position(|c| c == name) {
                    sel.set_selected_index(Some(IndexPath::new(idx + 1)), window, cx);
                }
            }
        }
    });
    let filter_ops: Vec<SharedString> = filter_ops_localized()
        .into_iter()
        .map(|(l, _)| l.into())
        .collect();
    session.filter_op_select.update(cx, |sel, cx| {
        let current = sel.selected_value().map(|v| v.to_string());
        sel.set_items(SearchableVec::new(filter_ops.clone()), window, cx);
        if let Some(label) = current {
            let op = filter_op_by_label(&label);
            if let Some(idx) = filter_ops_localized()
                .iter()
                .position(|(_, candidate)| *candidate == op)
            {
                sel.set_selected_index(Some(IndexPath::new(idx)), window, cx);
            }
        }
    });

    set_grid_empty(&session.content_table, t(Msg::NoRows), cx);
    set_grid_empty(&session.structure_table, t(Msg::NoColumns), cx);
    set_grid_empty(&session.index_table, t(Msg::NoIndexes), cx);
    set_grid_empty(&session.relation_table, t(Msg::NoForeignKeys), cx);
    set_grid_empty(&session.trigger_table, t(Msg::NoTriggers), cx);
    set_grid_empty(
        &session.query_result_table,
        t(Msg::RunQueryToSeeResults),
        cx,
    );
}

pub(crate) fn refresh_all_localized_placeholders(
    app: &AceApp,
    window: &mut Window,
    cx: &mut Context<AceApp>,
) {
    for tab in &app.tabs {
        refresh_draft_placeholders(&tab.draft, window, cx);
        if let Some(session) = &tab.session {
            refresh_session_placeholders(session, window, cx);
        }
        if let Some(sync) = &tab.sync {
            set_input_placeholder(&sync.table_filter, t(Msg::FilterTables), window, cx);
        }
    }
}

