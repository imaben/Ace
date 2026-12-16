//! Tables sidebar.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::loading::loading_pane;
use crate::gui::root::AceApp;
use crate::gui::state::{object_allows, ObjectAction, WorkspaceSession};
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, t_str, tf, Msg};
use ace_core::EngineKind;
use ace_driver::meta::ObjectKind;
use ace_io::ExportFormat;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    h_flex, v_flex, Disableable as _, Icon, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::widgets::{format_compact_count, xsmall_popup_item};

enum SidebarRow {
    Heading(SharedString),
    Object {
        name: SharedString,
        kind: ObjectKind,
        rows_estimate: Option<u64>,
        section: &'static str,
        pinned: bool,
        selected: bool,
    },
}


pub(super) fn should_expand_schema_row(
    is_expanded: bool,
    filter_active: bool,
    object_matches: bool,
) -> bool {
    is_expanded || (filter_active && object_matches)
}

fn table_list_context_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    window: &mut Window,
    cx: &mut Context<gpui_kit::component::menu::PopupMenu>,
    app: Entity<AceApp>,
    engine: EngineKind,
    database: String,
    table: String,
    kind: ObjectKind,
    is_pinned: bool,
) -> gpui_kit::component::menu::PopupMenu {
    let supports_mutations = app
        .read(cx)
        .active_tab()
        .session
        .as_ref()
        .is_some_and(WorkspaceSession::supports_gui_mutations);
    let can_browse = object_allows(engine, Some(kind), ObjectAction::BrowseData);
    let can_rename = supports_mutations && object_allows(engine, Some(kind), ObjectAction::Rename);
    let can_duplicate = object_allows(engine, Some(kind), ObjectAction::Duplicate);
    let can_truncate =
        supports_mutations && object_allows(engine, Some(kind), ObjectAction::Truncate);
    let can_drop = supports_mutations && object_allows(engine, Some(kind), ObjectAction::Drop);
    let can_export = object_allows(engine, Some(kind), ObjectAction::Export);
    let can_sync = object_allows(engine, Some(kind), ObjectAction::Sync);
    let pin_label = if is_pinned {
        t(Msg::UnpinTable)
    } else {
        t(Msg::PinTable)
    };

    fn act(
        app: Entity<AceApp>,
        database: String,
        table: String,
        f: impl Fn(&mut AceApp, String, String, &mut Window, &mut Context<AceApp>) + 'static,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        move |_, window, cx| {
            let database = database.clone();
            let table = table.clone();
            app.update(cx, |this, cx| f(this, database, table, window, cx));
        }
    }

    menu.item(xsmall_popup_item(t(Msg::CopyTableName)).on_click({
        let app = app.clone();
        let database = database.clone();
        let table = table.clone();
        move |_, _, cx| {
            app.update(cx, |this, cx| {
                this.copy_table_name(&database, &table, cx);
            });
        }
    }))
    .item(
        xsmall_popup_item(t(Msg::RenameTableEllipsis))
            .disabled(!can_rename)
            .on_click(act(
                app.clone(),
                database.clone(),
                table.clone(),
                move |this, schema, table, window, cx| {
                    this.open_rename_table_modal_for(schema, table, Some(kind), window, cx)
                },
            )),
    )
    .item(
        xsmall_popup_item(t(Msg::DuplicateTableEllipsis))
            .disabled(!can_duplicate)
            .on_click(act(
                app.clone(),
                database.clone(),
                table.clone(),
                move |this, schema, table, window, cx| {
                    this.open_duplicate_table_modal_for(schema, table, Some(kind), window, cx)
                },
            )),
    )
    .separator()
    .item(
        xsmall_popup_item(t(Msg::TruncateTableEllipsis))
            .disabled(!can_truncate)
            .on_click(act(
                app.clone(),
                database.clone(),
                table.clone(),
                move |this, schema, table, _, cx| {
                    this.request_truncate_table(schema, table, Some(kind), cx)
                },
            )),
    )
    .item(
        xsmall_popup_item(t(Msg::DeleteTableEllipsis))
            .disabled(!can_drop)
            .on_click(act(
                app.clone(),
                database.clone(),
                table.clone(),
                move |this, schema, table, _, cx| {
                    this.request_drop_table(schema, table, Some(kind), cx)
                },
            )),
    )
    .separator()
    .item(xsmall_popup_item(pin_label).on_click({
        let app = app.clone();
        let database = database.clone();
        let table = table.clone();
        move |_, _, cx| {
            app.update(cx, |this, cx| {
                this.toggle_pin_table(&database, &table, cx);
            });
        }
    }))
    .item(xsmall_popup_item(t(Msg::OpenTableInNewWindow)).on_click({
        let app = app.clone();
        let database = database.clone();
        let table = table.clone();
        move |_, _, cx| {
            app.update(cx, |this, cx| {
                this.open_table_in_new_window(database.clone(), table.clone(), Some(kind), cx);
            });
        }
    }))
    .separator()
    .submenu(t(Msg::ExportMenu), window, cx, {
        let app = app.clone();
        let table = table.clone();
        move |menu, _, _| {
            let item = |label: SharedString, format: ExportFormat| {
                let app = app.clone();
                let table = table.clone();
                xsmall_popup_item(label)
                    .disabled(!can_export)
                    .on_click(move |_, window, cx| {
                        app.update(cx, |this, cx| {
                            this.open_export_modal_for_table(table.clone(), format, window, cx);
                        });
                    })
            };
            menu.item(item(t(Msg::ExportAsSqlDump), ExportFormat::Sql))
                .item(item(t(Msg::ExportAsCsvFile), ExportFormat::Csv))
                .item(item(t(Msg::ExportAsXmlFile), ExportFormat::Xml))
        }
    })
    .submenu(t(Msg::SyncTableMenu), window, cx, {
        let app = app.clone();
        let table = table.clone();
        move |menu, _, _| {
            let item = |label: SharedString, scope: crate::gui::sync::SyncScope| {
                let app = app.clone();
                let table = table.clone();
                xsmall_popup_item(label)
                    .disabled(!can_sync)
                    .on_click(move |_, window, cx| {
                        app.update(cx, |this, cx| {
                            this.open_sync(
                                Some(table.clone()),
                                scope,
                                crate::gui::sync::DataPolicy::InsertOnly,
                                window,
                                cx,
                            );
                        });
                    })
            };
            menu.item(item(
                t(Msg::SyncStructureEllipsis),
                crate::gui::sync::SyncScope::Structure,
            ))
            .item(item(
                t(Msg::SyncDataEllipsis),
                crate::gui::sync::SyncScope::Data,
            ))
            .item(item(
                t(Msg::SyncStructureAndDataEllipsis),
                crate::gui::sync::SyncScope::StructureAndData,
            ))
        }
    })
    .separator()
    .item(
        xsmall_popup_item(t(Msg::ShowCreateTableSyntax))
            .disabled(!can_browse)
            .on_click(act(
                app.clone(),
                database.clone(),
                table.clone(),
                |this, _schema, table, window, cx| {
                    this.show_or_copy_create_table_syntax(table, false, window, cx);
                },
            )),
    )
    .item(
        xsmall_popup_item(t(Msg::CopyCreateTableSyntax))
            .disabled(!can_browse)
            .on_click(act(app, database, table, |this, _schema, table, window, cx| {
                this.show_or_copy_create_table_syntax(table, true, window, cx);
            })),
    )
}

fn render_sidebar_row(
    row: &SidebarRow,
    engine: EngineKind,
    db: &str,
    p: Palette,
    cx: &mut Context<AceApp>,
) -> AnyElement {
    let (name, kind, rows_estimate, section, pinned, selected) = match row {
        SidebarRow::Heading(title) => {
            return div()
                .px(px(10.))
                .pt(px(8.))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_muted)
                .child(title.clone())
                .into_any_element();
        }
        SidebarRow::Object {
            name,
            kind,
            rows_estimate,
            section,
            pinned,
            selected,
        } => (name, *kind, *rows_estimate, *section, *pinned, *selected),
    };
    let icon = match kind {
        ObjectKind::View | ObjectKind::MaterializedView => Lucide::Eye,
        ObjectKind::Procedure | ObjectKind::Function => Lucide::Code,
        _ => Lucide::Table2,
    };
    let click_name = name.clone();
    let click_schema = db.to_string();
    let menu_name = name.clone();
    let menu_db = db.to_string();
    let app = cx.entity();

    h_flex()
        .id(SharedString::from(format!("obj-{section}-{db}-{name}")))
        .h(px(25.))
        .w_full()
        .px(px(9.))
        .gap(px(7.))
        .items_center()
        .rounded(px(5.))
        .cursor_pointer()
        .when(selected, |el| el.bg(p.selected_bg))
        .when(!selected, |el| el.hover(|h| h.bg(p.hover_bg)))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.select_sidebar_object(
                click_schema.clone(),
                click_name.to_string(),
                kind,
                window,
                cx,
            );
        }))
        .context_menu(move |menu, window, cx| {
            let already_selected = app
                .read(cx)
                .active_tab()
                .session
                .as_ref()
                .map(|s| s.is_sidebar_row_selected(&menu_db, &menu_name, kind))
                .unwrap_or(false);
            if !already_selected {
                let schema = menu_db.clone();
                let name = menu_name.to_string();
                app.update(cx, |this, cx| {
                    this.select_sidebar_object(schema, name, kind, window, cx);
                });
            }
            table_list_context_menu(
                menu,
                window,
                cx,
                app.clone(),
                engine,
                menu_db.clone(),
                menu_name.to_string(),
                kind,
                pinned,
            )
        })
        .child(Icon::new(icon).size(px(12.)).text_color(if selected {
            p.accent
        } else {
            p.text_muted
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_xs()
                .when(selected, |el| {
                    el.font_weight(FontWeight::MEDIUM).text_color(p.text)
                })
                .when(!selected, |el| el.text_color(p.text_secondary))
                .child(name.clone()),
        )
        .when(pinned && section != "pin", |el| {
            el.child(
                Icon::new(Lucide::Pin)
                    .size(px(10.))
                    .text_color(p.text_disabled),
            )
        })
        .when_some(rows_estimate.map(format_compact_count), |el, count| {
            el.child(
                div()
                    .text_size(px(10.))
                    .text_color(p.text_disabled)
                    .child(count),
            )
        })
        .into_any_element()
}



impl AceApp {
    pub(super) fn render_tables_sidebar(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let filter = session.object_filter.read(cx).value().to_string();
        let selected_table = session.selected_table.as_deref();
        let selected_schema = session.object_schema().to_string();
        let uses_schema = session.uses_schema_browser();
        let engine = session.info.engine;
        let app = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut flat_rows: Vec<SidebarRow> = Vec::new();

        let filter_active = !filter.trim().is_empty();
        let push_section = |title: SharedString,
                            items: &[&ace_driver::meta::DatabaseObject],
                            schema: &str,
                            prefix: &'static str,
                            indent: bool,
                            rows: &mut Vec<AnyElement>| {
            if items.is_empty() {
                return;
            }
            // In the schema tree (Postgres/Kingbase) a kind group is a tree node:
            // indented one level under its schema, with the same chevron, and it
            // can be collapsed. A filter always shows matching objects.
            let group_key = format!("{schema}\u{1f}{prefix}");
            let collapsed = indent
                && !filter_active
                && session.collapsed_sidebar_groups.contains(&group_key);
            if indent {
                let click_key = group_key.clone();
                rows.push(
                    h_flex()
                        .id(SharedString::from(format!("grp-{schema}-{prefix}")))
                        .h(px(24.))
                        .w_full()
                        .pl(px(24.))
                        .pr(px(8.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|h| h.bg(p.hover_bg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sidebar_group(click_key.clone(), cx);
                        }))
                        .child(
                            Icon::new(if collapsed {
                                Lucide::ChevronRight
                            } else {
                                Lucide::ChevronDown
                            })
                            .size(px(12.))
                            .text_color(p.text_muted),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_secondary)
                                .child(format!("{title} ({})", items.len())),
                        )
                        .into_any_element(),
                );
            } else {
                rows.push(
                    div()
                        .px(px(10.))
                        .pt(px(8.))
                        .pb(px(3.))
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child(format!("{title} ({})", items.len()))
                        .into_any_element(),
                );
            }
            if collapsed {
                return;
            }
            for obj in items {
                let name = obj.name.clone();
                let schema_owned = schema.to_string();
                let is_sel = session.is_sidebar_row_selected(schema, &name, obj.kind);
                let is_pin = self
                    .pinned_tables
                    .iter()
                    .any(|(d, t)| d == schema && t == &name);
                let icon = match obj.kind {
                    ObjectKind::View | ObjectKind::MaterializedView => Lucide::Eye,
                    ObjectKind::Procedure | ObjectKind::Function => Lucide::Code,
                    _ => Lucide::Table2,
                };
                let rows_hint = obj.rows_estimate.map(format_compact_count);
                let click_name = name.clone();
                let click_schema = schema_owned.clone();
                let click_kind = obj.kind;
                let menu_name = name.clone();
                let menu_db = schema_owned.clone();
                let menu_kind = obj.kind;
                let menu_pinned = is_pin;
                let menu_app = app.clone();

                rows.push(
                    h_flex()
                        .id(SharedString::from(format!(
                            "obj-{prefix}-{schema}-{name}"
                        )))
                        .h(px(25.))
                        .w_full()
                        .px(px(9.))
                        .when(indent, |el| el.pl(px(46.)))
                        .gap(px(7.))
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(is_sel, |el| el.bg(p.selected_bg))
                        .when(!is_sel, |el| el.hover(|h| h.bg(p.hover_bg)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_sidebar_object(
                                click_schema.clone(),
                                click_name.clone(),
                                click_kind,
                                window,
                                cx,
                            );
                        }))
                        .context_menu(move |menu, window, cx| {
                            let already_selected = menu_app
                                .read(cx)
                                .active_tab()
                                .session
                                .as_ref()
                                .map(|s| {
                                    s.is_sidebar_row_selected(&menu_db, &menu_name, menu_kind)
                                })
                                .unwrap_or(false);
                            if !already_selected {
                                let schema = menu_db.clone();
                                let name = menu_name.clone();
                                let kind = menu_kind;
                                menu_app.update(cx, |this, cx| {
                                    this.select_sidebar_object(schema, name, kind, window, cx);
                                });
                            }
                            table_list_context_menu(
                                menu,
                                window,
                                cx,
                                menu_app.clone(),
                                engine,
                                menu_db.clone(),
                                menu_name.clone(),
                                menu_kind,
                                menu_pinned,
                            )
                        })
                        .child(Icon::new(icon).size(px(12.)).text_color(if is_sel {
                            p.accent
                        } else {
                            p.text_muted
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .when(is_sel, |el| {
                                    el.font_weight(FontWeight::MEDIUM).text_color(p.text)
                                })
                                .when(!is_sel, |el| el.text_color(p.text_secondary))
                                .child(name),
                        )
                        .when(is_pin && prefix != "pin", |el| {
                            el.child(
                                Icon::new(Lucide::Pin)
                                    .size(px(10.))
                                    .text_color(p.text_disabled),
                            )
                        })
                        .when_some(rows_hint, |el, cnt| {
                            el.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.text_disabled)
                                    .child(cnt),
                            )
                        })
                        .into_any_element(),
                );
            }
        };

        let item_count: usize;
        if uses_schema {
            let filter_lc = filter.trim().to_lowercase();
            for schema in &session.schemas {
                let loaded = session.has_schema_objects_loaded(schema);
                let loaded_objs = session.objects_in_schema(schema);
                let search_objs: &[ace_driver::meta::DatabaseObject] =
                    if !filter_lc.is_empty() && !loaded {
                        session
                            .search_matches
                            .get(schema)
                            .map(|v| v.as_slice())
                            .unwrap_or(&[])
                    } else {
                        &[]
                    };
                let objs = if loaded { loaded_objs } else { search_objs };
                let schema_matches =
                    filter_lc.is_empty() || schema.to_lowercase().contains(&filter_lc);
                let object_matches = objs
                    .iter()
                    .any(|o| filter_lc.is_empty() || o.name.to_lowercase().contains(&filter_lc));
                if !filter_lc.is_empty() && !schema_matches && !object_matches {
                    continue;
                }

                let expanded = should_expand_schema_row(
                    session.expanded_schemas.contains(schema),
                    !filter_lc.is_empty(),
                    object_matches,
                );
                let schema_click = schema.clone();
                let schema_menu = schema.clone();
                let schema_app = app.clone();
                rows.push(
                    h_flex()
                        .id(SharedString::from(format!("schema-{schema}")))
                        .h(px(26.))
                        .w_full()
                        .px(px(8.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|h| h.bg(p.hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_schema_expanded(schema_click.clone(), window, cx);
                        }))
                        .context_menu(move |menu, _, _| {
                            let app = schema_app.clone();
                            let sch = schema_menu.clone();
                            menu.item(xsmall_popup_item(t(Msg::RefreshSchema)).on_click(
                                move |_, window, cx| {
                                    let sch = sch.clone();
                                    app.update(cx, |this, cx| {
                                        this.refresh_schema_objects(sch, window, cx);
                                    });
                                },
                            ))
                        })
                        .child(
                            Icon::new(if expanded {
                                Lucide::ChevronDown
                            } else {
                                Lucide::ChevronRight
                            })
                            .size(px(12.))
                            .text_color(p.text_muted),
                        )
                        .child(
                            Icon::new(Lucide::Folder)
                                .size(px(12.))
                                .text_color(p.text_muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .child(schema.clone()),
                        )
                        .into_any_element(),
                );

                if expanded {
                    let section_filter = if schema_matches && !object_matches {
                        ""
                    } else {
                        filter.as_str()
                    };
                    let sections = crate::gui::table_list_menu::partition_sidebar_objects(
                        objs,
                        &self.pinned_tables,
                        schema,
                        section_filter,
                    );
                    push_section(
                        t(Msg::SectionPinned),
                        &sections.pinned,
                        schema,
                        "pin",
                        true,
                        &mut rows,
                    );
                    push_section(
                        t(Msg::SectionTables),
                        &sections.tables,
                        schema,
                        "tbl",
                        true,
                        &mut rows,
                    );
                    push_section(
                        t(Msg::SectionViews),
                        &sections.views,
                        schema,
                        "vw",
                        true,
                        &mut rows,
                    );
                    push_section(
                        t(Msg::SectionMaterializedViews),
                        &sections.materialized_views,
                        schema,
                        "mv",
                        true,
                        &mut rows,
                    );
                    push_section(
                        t(Msg::SectionFunctions),
                        &sections.routines,
                        schema,
                        "fn",
                        true,
                        &mut rows,
                    );
                }
            }
            item_count = session.schema_objects.values().map(|v| v.len()).sum();
            if rows.is_empty() {
                rows.push(
                    div()
                        .px(px(12.))
                        .py(px(20.))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if session.current_db.is_empty() {
                            t(Msg::ChooseADatabaseAbove)
                        } else if session.schemas.is_empty() {
                            t(Msg::NoSchemasInDatabase)
                        } else if filter.is_empty() {
                            t(Msg::NoTablesInDatabase)
                        } else {
                            t(Msg::NoMatchingObjects)
                        })
                        .into_any_element(),
                );
            }
        } else {
            let db = selected_schema.clone();
            let sections = crate::gui::table_list_menu::partition_sidebar_objects(
                &session.objects,
                &self.pinned_tables,
                &db,
                &filter,
            );
            let is_pinned = |name: &str| {
                crate::gui::table_list_menu::is_table_pinned(&self.pinned_tables, &db, name)
            };
            for (title, items, section) in [
                (Msg::SectionPinned, sections.pinned, "pin"),
                (Msg::SectionTables, sections.tables, "tbl"),
                (Msg::SectionViews, sections.views, "vw"),
                (Msg::SectionMaterializedViews, sections.materialized_views, "mv"),
                (Msg::SectionRoutines, sections.routines, "fn"),
            ] {
                if items.is_empty() {
                    continue;
                }
                flat_rows.push(SidebarRow::Heading(
                    format!("{} ({})", t_str(title), items.len()).into(),
                ));
                flat_rows.extend(items.into_iter().map(|obj| SidebarRow::Object {
                    name: obj.name.as_str().into(),
                    kind: obj.kind,
                    rows_estimate: obj.rows_estimate,
                    section,
                    pinned: is_pinned(&obj.name),
                    selected: session.is_sidebar_row_selected(&db, &obj.name, obj.kind),
                }));
            }
            item_count = session.objects.len();
        }

        let db = selected_schema;
        let is_selected_pinned = selected_table
            .map(|t| self.pinned_tables.iter().any(|(d, n)| d == &db && n == t))
            .unwrap_or(false);

        let object_list = if uses_schema {
            div()
                .size_full()
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .w_full()
                        .px(px(5.))
                        .pb(px(10.))
                        .gap(px(1.))
                        .children(rows),
                )
                .into_any_element()
        } else if flat_rows.is_empty() {
            div()
                .px(px(17.))
                .py(px(20.))
                .text_xs()
                .text_color(p.text_muted)
                .child(if session.current_db.is_empty() {
                    t(Msg::ChooseADatabaseAbove)
                } else if filter.is_empty() {
                    t(Msg::NoTablesInDatabase)
                } else {
                    t(Msg::NoMatchingObjects)
                })
                .into_any_element()
        } else {
            let scroll = &session.object_list_scroll;
            let list = uniform_list(
                "sidebar-object-list",
                flat_rows.len(),
                cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                    flat_rows[range]
                        .iter()
                        .map(|row| {
                            div()
                                .h(px(26.))
                                .w_full()
                                .child(render_sidebar_row(row, engine, &db, p, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full()
            .px(px(5.))
            .pb(px(10.))
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .track_scroll(scroll);
            div()
                .relative()
                .size_full()
                .child(ScrollBounce::new(
                    "sidebar-object-scroll-bounce",
                    scroll,
                    list,
                ))
                .vertical_scrollbar(scroll)
                .into_any_element()
        };

        v_flex()
            .size_full()
            .bg(p.sidebar_bg)
            .child(
                div().px(px(8.)).py(px(8.)).child(
                    Input::new(&session.object_filter)
                        .with_size(CONTROL_SIZE)
                        .cleanable(true)
                        .prefix(
                            Icon::new(Lucide::Search)
                                .size(px(12.))
                                .text_color(p.text_muted),
                        ),
                ),
            )
            // Scrollable objects list (with scoped non-blocking loading indicator)
            .child(div().flex_1().min_h_0().w_full().child(loading_pane(
                "sidebar-objects-loading",
                session.loading.objects(),
                if uses_schema {
                    session.schemas.is_empty()
                } else {
                    session.objects.is_empty()
                },
                t(Msg::LoadingTables),
                p,
                object_list,
            )))
            .child(
                h_flex()
                    .h(px(30.))
                    .w_full()
                    .px(px(6.))
                    .gap(px(2.))
                    .items_center()
                    .bg(p.sidebar_bg)
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        Button::new("tbl-add")
                            .disabled(!session.supports_gui_mutations())
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Plus).size(px(13.)))
                            .tooltip(t(Msg::NewTable))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_table_modal(window, cx);
                            })),
                    )
                    .child(
                        Button::new("tbl-drop")
                            .ghost()
                            .xsmall()
                            .disabled(
                                !session.supports_gui_mutations()
                                    || !session.can_perform_on_selected(ObjectAction::Drop),
                            )
                            .icon(Icon::new(Lucide::Minus).size(px(13.)))
                            .tooltip(t(Msg::DropSelectedTable))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_drop_selected_table(cx);
                            })),
                    )
                    .child(
                        Button::new("tbl-pin")
                            .ghost()
                            .xsmall()
                            .toggled(is_selected_pinned)
                            .icon(
                                Icon::new(if is_selected_pinned {
                                    Lucide::PinOff
                                } else {
                                    Lucide::Pin
                                })
                                .size(px(12.)),
                            )
                            .tooltip(t(Msg::PinUnpinSelectedTable))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_pin_selected_table(cx);
                            })),
                    )
                    .child(
                        Button::new("tbl-refresh")
                            .ghost()
                            .xsmall()
                            .loading(session.loading.objects())
                            .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                            .tooltip(t(Msg::RefreshTables))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh_current_database_objects(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .pr(px(4.))
                            .text_size(px(11.))
                            .text_color(p.text_muted)
                            .child(tf(
                                Msg::ItemsCount,
                                &[("count", &item_count.to_string())],
                            )),
                    ),
            )
            .into_any_element()
    }


}
