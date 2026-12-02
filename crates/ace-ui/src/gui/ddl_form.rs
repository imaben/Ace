//! Helpers for dialect-aware Create Table / Edit Column dropdowns.

use crate::i18n::{t, tf, Msg};
use ace_core::EngineKind;
use ace_sql::schema::{
    data_types, default_collation_for, filter_collations, optional_value, ColumnSpec, DdlCatalog,
    TableCreateSpec, CUSTOM_TYPE_OPTION, DEFAULT_OPTION,
};
use gpui_kit::component::select::SelectItem;
use gpui_kit::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub value: SharedString,
    pub title: SharedString,
}

impl SelectOption {
    pub fn new(value: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            title: title.into(),
        }
    }
}

impl SelectItem for SelectOption {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

pub fn default_named(name: &str) -> SharedString {
    tf(Msg::DefaultNamed, &[("name", name)]).into()
}

pub fn table_default_named(name: &str) -> SharedString {
    tf(Msg::TableDefaultNamed, &[("name", name)]).into()
}

pub fn default_unnamed() -> SharedString {
    t(Msg::DefaultUnnamed)
}

pub fn type_options(engine: EngineKind, current: &str) -> Vec<SelectOption> {
    let mut items: Vec<SelectOption> = data_types(engine)
        .iter()
        .map(|t| SelectOption::new(*t, *t))
        .collect();
    let current = current.trim();
    if !current.is_empty()
        && current != CUSTOM_TYPE_OPTION
        && !items
            .iter()
            .any(|i| i.value.as_ref().eq_ignore_ascii_case(current))
    {
        items.push(SelectOption::new(current.to_string(), current.to_string()));
    }
    items.push(SelectOption::new(
        CUSTOM_TYPE_OPTION,
        t(Msg::CustomTypeOption),
    ));
    items
}

pub fn engine_options(catalog: &DdlCatalog) -> Vec<SelectOption> {
    let mut items = Vec::new();
    let default_title = catalog
        .default_engine
        .as_deref()
        .map(default_named)
        .unwrap_or_else(default_unnamed);
    items.push(SelectOption::new(DEFAULT_OPTION, default_title));
    for eng in &catalog.table_engines {
        if !items
            .iter()
            .any(|i| i.value.as_ref().eq_ignore_ascii_case(eng))
        {
            items.push(SelectOption::new(eng.clone(), eng.clone()));
        }
    }
    items
}

pub fn charset_options(
    catalog: &DdlCatalog,
    inherited: Option<&str>,
    extra: Option<&str>,
) -> Vec<SelectOption> {
    let inherited = optional_value(inherited);
    let default_title = inherited
        .as_deref()
        .or(catalog.default_charset.as_deref())
        .map(default_named)
        .unwrap_or_else(default_unnamed);
    let mut items = vec![SelectOption::new(DEFAULT_OPTION, default_title)];
    let mut utf8 = Vec::new();
    let mut rest = Vec::new();
    for cs in &catalog.character_sets {
        let title = match cs
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(desc) => format!("{desc} ({})", cs.name),
            None => cs.name.clone(),
        };
        let opt = SelectOption::new(cs.name.clone(), title);
        if cs.name.to_ascii_lowercase().starts_with("utf8") {
            utf8.push(opt);
        } else {
            rest.push(opt);
        }
    }
    items.extend(utf8);
    items.extend(rest);
    if let Some(extra) = optional_value(extra) {
        if !items
            .iter()
            .any(|i| i.value.as_ref().eq_ignore_ascii_case(&extra))
        {
            items.push(SelectOption::new(extra.clone(), extra));
        }
    }
    items
}

pub fn collation_options(
    catalog: &DdlCatalog,
    selected_charset: Option<&str>,
    inherited_charset: Option<&str>,
    inherited_collation: Option<&str>,
    extra: Option<&str>,
    charset_is_inherited: bool,
) -> Vec<SelectOption> {
    let effective_charset = optional_value(selected_charset)
        .or_else(|| optional_value(inherited_charset))
        .or_else(|| catalog.default_charset.clone());
    let default_label = if charset_is_inherited {
        optional_value(inherited_collation)
            .or_else(|| default_collation_for(catalog, effective_charset.as_deref()))
            .map(|name| table_default_named(&name))
            .or_else(|| catalog.default_collation.as_deref().map(default_named))
            .unwrap_or_else(default_unnamed)
    } else {
        default_collation_for(catalog, effective_charset.as_deref())
            .map(|n| default_named(&n))
            .unwrap_or_else(default_unnamed)
    };
    let mut items = vec![SelectOption::new(DEFAULT_OPTION, default_label)];
    for col in filter_collations(catalog, effective_charset.as_deref()) {
        if !items
            .iter()
            .any(|i| i.value.as_ref().eq_ignore_ascii_case(&col.name))
        {
            items.push(SelectOption::new(col.name.clone(), col.name.clone()));
        }
    }
    if let Some(extra) = optional_value(extra) {
        if !items
            .iter()
            .any(|i| i.value.as_ref().eq_ignore_ascii_case(&extra))
        {
            items.push(SelectOption::new(extra.clone(), extra));
        }
    }
    items
}

pub fn selected_index(items: &[SelectOption], value: Option<&str>) -> Option<usize> {
    let value = value.map(str::trim).filter(|s| !s.is_empty())?;
    items
        .iter()
        .position(|i| i.value.as_ref().eq_ignore_ascii_case(value))
}

pub fn column_from_form(
    _engine: EngineKind,
    name: String,
    type_value: String,
    custom_type: String,
    length: String,
    charset: String,
    collation: String,
    default_val: String,
    comment: String,
    nullable: bool,
    auto_increment: bool,
    unsigned: bool,
    zerofill: bool,
    on_update: bool,
    primary_key: bool,
) -> ColumnSpec {
    let is_custom = type_value == CUSTOM_TYPE_OPTION;
    let data_type = if is_custom {
        custom_type.trim().to_string()
    } else {
        type_value
    };
    ColumnSpec {
        name: name.trim().to_string(),
        data_type,
        length: optional_value(Some(length.as_str())),
        unsigned,
        zerofill,
        charset: optional_value(Some(charset.as_str())),
        collation: optional_value(Some(collation.as_str())),
        nullable,
        auto_increment,
        default: optional_value(Some(default_val.as_str())),
        on_update_current_timestamp: on_update,
        comment: optional_value(Some(comment.as_str())),
        primary_key,
    }
}

pub fn table_from_form(
    engine_kind: EngineKind,
    database: String,
    name: String,
    table_engine: String,
    charset: String,
    collation: String,
    comment: String,
) -> TableCreateSpec {
    TableCreateSpec {
        engine_kind,
        database,
        name: name.trim().to_string(),
        table_engine: optional_value(Some(table_engine.as_str())),
        charset: optional_value(Some(charset.as_str())),
        collation: optional_value(Some(collation.as_str())),
        comment: optional_value(Some(comment.as_str())),
    }
}
