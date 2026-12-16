//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::ddl_form::{
    charset_options, collation_options, column_from_form,
    type_options, SelectOption,
};
use crate::gui::ddl_messages::ddl_error_message;
use crate::gui::root::{
    new_input, new_select, read_input_val, read_select, replace_select_items,
    set_input_placeholder, set_input_val, AceApp,
};
use crate::gui::state::{
    ConfirmAction, ModalState, NoticeTone, ObjectAction,
};
use crate::i18n::{t, t_str, tf, Msg};
use ace_core::EngineKind;
use ace_sql::schema::{default_length_for, length_placeholder_for, type_length_spec};
use ace_sql::{ColumnSpec, DdlError};
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn inherited_table_charset_collation(&self) -> (Option<String>, Option<String>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return (None, None);
        };
        let meta = s.table_meta.as_ref();
        (
            meta.and_then(|m| m.charset.clone())
                .or_else(|| s.ddl_catalog.default_charset.clone()),
            meta.and_then(|m| m.collation.clone())
                .or_else(|| s.ddl_catalog.default_collation.clone()),
        )
    }

    pub(crate) fn bind_column_form_selects(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        engine_kind: EngineKind,
        data_type: &Entity<SelectState<SearchableVec<SelectOption>>>,
        charset: &Entity<SelectState<SearchableVec<SelectOption>>>,
        length: &Entity<InputState>,
    ) {
        let length = length.clone();
        let initial_type = read_select(data_type, cx);
        let mut prev_spec = type_length_spec(engine_kind, &initial_type);
        let type_sub = cx.subscribe_in(
            data_type,
            window,
            move |this, _, ev: &SelectEvent<SearchableVec<SelectOption>>, window, cx| {
                if let SelectEvent::Confirm(Some(typ)) = ev {
                    let typ = typ.to_string();
                    let next_spec = type_length_spec(engine_kind, &typ);
                    // Reset length when switching between incompatible length
                    // kinds (e.g. VARCHAR's 255 -> TIMESTAMP fractional seconds),
                    // while preserving user input across compatible types.
                    if next_spec != prev_spec {
                        let next_val = default_length_for(&typ).unwrap_or("");
                        set_input_val(&length, next_val, window, cx);
                    } else if read_input_val(&length, cx).trim().is_empty() {
                        if let Some(def) = default_length_for(&typ) {
                            set_input_val(&length, def, window, cx);
                        }
                    }
                    prev_spec = next_spec;
                    set_input_placeholder(
                        &length,
                        length_placeholder_for(engine_kind, &typ),
                        window,
                        cx,
                    );
                    this.refresh_edit_column_collations(window, cx);
                    cx.notify();
                }
            },
        );
        self.bind_modal_sub(type_sub);
        let charset_sub = cx.subscribe_in(
            charset,
            window,
            |this, _, ev: &SelectEvent<SearchableVec<SelectOption>>, window, cx| {
                let SelectEvent::Confirm(_) = ev;
                this.refresh_edit_column_collations(window, cx);
            },
        );
        self.bind_modal_sub(charset_sub);
    }

    pub(crate) fn refresh_edit_column_collations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let catalog = s.ddl_catalog.clone();
        let (inherited_cs, inherited_col) = self.inherited_table_charset_collation();
        let Some(ModalState::EditColumn {
            charset, collation, ..
        }) = self.modal.as_ref()
        else {
            return;
        };
        let selected = read_select(charset, cx);
        let inherited = selected.is_empty();
        let items = collation_options(
            &catalog,
            if inherited {
                None
            } else {
                Some(selected.as_str())
            },
            inherited_cs.as_deref(),
            inherited_col.as_deref(),
            None,
            inherited,
        );
        let collation = collation.clone();
        replace_select_items(&collation, items, None, window, cx);
        cx.notify();
    }

    pub(crate) fn open_column_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        table: String,
        existing: Option<ColumnSpec>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let engine_kind = s.info.engine;
        let catalog = s.ddl_catalog.clone();
        let (inherited_cs, inherited_col) = self.inherited_table_charset_collation();
        self._modal_subscriptions.clear();

        let editing_old_name = existing.as_ref().map(|c| c.name.clone());
        let current_type = existing
            .as_ref()
            .map(|c| c.data_type.clone())
            .unwrap_or_else(|| "VARCHAR".into());
        let type_items = type_options(engine_kind, &current_type);
        let data_type = new_select(window, cx, type_items, Some(current_type.as_str()), true);

        let explicit_charset = existing.as_ref().and_then(|c| c.charset.clone());
        let charset_items = charset_options(
            &catalog,
            inherited_cs.as_deref(),
            explicit_charset.as_deref(),
        );
        let charset = new_select(window, cx, charset_items, explicit_charset.as_deref(), true);
        let charset_is_inherited = explicit_charset.is_none();
        let explicit_collation = existing.as_ref().and_then(|c| c.collation.clone());
        let collation_items = collation_options(
            &catalog,
            explicit_charset.as_deref(),
            inherited_cs.as_deref(),
            inherited_col.as_deref(),
            explicit_collation.as_deref(),
            charset_is_inherited,
        );
        let collation = new_select(
            window,
            cx,
            collation_items,
            explicit_collation.as_deref(),
            true,
        );

        let length_val = existing
            .as_ref()
            .and_then(|c| c.length.clone())
            .or_else(|| {
                if existing.is_none() {
                    default_length_for(&current_type).map(|s| s.to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let length = new_input(
            window,
            cx,
            length_val,
            length_placeholder_for(engine_kind, &current_type),
            false,
        );
        self.bind_column_form_selects(window, cx, engine_kind, &data_type, &charset, &length);

        let spec = existing.clone();
        self.modal = Some(ModalState::EditColumn {
            table,
            editing_old_name,
            original: existing.clone(),
            engine_kind,
            name: new_input(
                window,
                cx,
                spec.as_ref().map(|c| c.name.as_str()).unwrap_or(""),
                "column_name",
                false,
            ),
            data_type,
            custom_type: new_input(window, cx, "", t(Msg::CustomType), false),
            length,
            charset,
            collation,
            default_val: new_input(
                window,
                cx,
                spec.as_ref()
                    .and_then(|c| c.default.clone())
                    .unwrap_or_default(),
                t(Msg::OptionalDefault),
                false,
            ),
            comment: new_input(
                window,
                cx,
                spec.as_ref()
                    .and_then(|c| c.comment.clone())
                    .unwrap_or_default(),
                t(Msg::OptionalComment),
                false,
            ),
            nullable: spec.as_ref().map(|c| c.nullable).unwrap_or(true),
            auto_increment: spec.as_ref().map(|c| c.auto_increment).unwrap_or(false),
            unsigned: spec.as_ref().map(|c| c.unsigned).unwrap_or(false),
            zerofill: spec.as_ref().map(|c| c.zerofill).unwrap_or(false),
            on_update: spec
                .as_ref()
                .map(|c| c.on_update_current_timestamp)
                .unwrap_or(false),
            primary_key: spec.as_ref().map(|c| c.primary_key).unwrap_or(false),
        });
        self.request_ddl_catalog_refresh(window, cx);
        cx.notify();
    }

    pub(crate) fn open_add_column_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = self.active_tab().session.as_ref().and_then(|s| {
            if !s.can_perform_on_selected(ObjectAction::EditStructure) {
                return None;
            }
            s.selected_table.clone()
        }) else {
            return;
        };
        self.open_column_modal(window, cx, table, None);
    }

    pub(crate) fn open_edit_selected_column_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.can_perform_on_selected(ObjectAction::EditStructure) {
            return;
        }
        let engine = s.info.engine;
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some(row_ix) = s.selected_structure_row else {
            self.set_session_status(t_str(Msg::SelectAColumnRowFirst), cx);
            return;
        };
        let Some(col) = s
            .table_meta
            .as_ref()
            .and_then(|m| m.columns.get(row_ix))
            .cloned()
        else {
            return;
        };
        let spec = ColumnSpec::from_meta(engine, &col);
        self.open_column_modal(window, cx, table, Some(spec));
    }

    pub(crate) fn commit_edit_column(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::EditColumn {
            table,
            editing_old_name,
            original,
            engine_kind,
            name,
            data_type,
            custom_type,
            length,
            charset,
            collation,
            default_val,
            comment,
            nullable,
            auto_increment,
            unsigned,
            zerofill,
            on_update,
            primary_key,
        }) = self.modal.take()
        else {
            return;
        };
        self._modal_subscriptions.clear();
        let spec = column_from_form(
            engine_kind,
            original.as_ref(),
            read_input_val(&name, cx),
            read_select(&data_type, cx),
            read_input_val(&custom_type, cx),
            read_input_val(&length, cx),
            read_select(&charset, cx),
            read_select(&collation, cx),
            read_input_val(&default_val, cx),
            read_input_val(&comment, cx),
            nullable,
            auto_increment,
            unsigned,
            zerofill,
            on_update,
            primary_key,
        );
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        let editing_existing_column = editing_old_name.is_some();
        let sqls = if let Some(old) = editing_old_name {
            match ace_sql::change_column_sqls(
                engine_kind,
                s.object_schema(),
                &table,
                &old,
                original.as_ref(),
                &spec,
            ) {
                Ok(sqls) => sqls,
                Err(DdlError::SqliteAlterUnsupported) => {
                    self.show_notice(
                        t_str(Msg::SaveColumn),
                        t_str(Msg::SqliteCannotModifyColumn),
                        NoticeTone::Info,
                        cx,
                    );
                    return;
                }
                Err(e) => {
                    self.show_error_notice(t_str(Msg::SaveColumn), ddl_error_message(&e), cx);
                    return;
                }
            }
        } else {
            match ace_sql::add_column_sqls(engine_kind, s.object_schema(), &table, &spec) {
                Ok(sqls) => sqls,
                Err(e) => {
                    self.show_error_notice(t_str(Msg::AddColumn), ddl_error_message(&e), cx);
                    return;
                }
            }
        };
        if sqls.is_empty() {
            return;
        }
        self.exec_ddl_sqls(
            sqls,
            editing_existing_column,
            t_str(Msg::ColumnSaved),
            window,
            cx,
        );
    }

    pub(crate) fn request_drop_selected_column(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.active_tab().session.as_ref() else {
            return;
        };
        if !s.can_perform_on_selected(ObjectAction::EditStructure) {
            return;
        }
        let Some(table) = s.selected_table.clone() else {
            return;
        };
        let Some(row_ix) = s.selected_structure_row else {
            self.set_session_status(t_str(Msg::SelectAColumnFirst), cx);
            return;
        };
        let Some(col) = s
            .table_meta
            .as_ref()
            .and_then(|m| m.columns.get(row_ix))
            .map(|c| c.name.clone())
        else {
            return;
        };
        self.modal = Some(ModalState::Confirm {
            title: tf(Msg::DropColumnTitle, &[("column", &col)]),
            message: tf(
                Msg::DropColumnMessage,
                &[("column", &col), ("table", &table)],
            ),
            confirm_label: t_str(Msg::DropColumn).to_string(),
            sql: None,
            action: ConfirmAction::DropColumn { table, column: col },
        });
        cx.notify();
    }
}
