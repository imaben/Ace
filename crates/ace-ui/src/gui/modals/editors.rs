//! Specialized field editors (JSON, BLOB/Hex, Image, Geometry, Text),
//! single/batch row editor modal, and insert-row sheet.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::field_editors::{
    build_json_tree, bytes_sha256_short, detect_binary_signature, detect_image_info,
    format_byte_size, format_hex_dump, geojson_to_geometry, inspect_json, parse_geometry_text,
    summarize_write_value, FieldEditorMode, ParsedGeometry,
};
use crate::gui::modals::modal_shell;
use crate::gui::root::{read_input_val, AceApp};
use crate::gui::state::{
    FieldEditorState, GeometryEditFormat, HexEditSubMode, JsonViewMode, ModalState,
    RowEditorModalState,
};
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const HEX_DUMP_MAX_BYTES: usize = 8192;

impl AceApp {
    pub(crate) fn render_editor_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match modal {
            ModalState::FieldEditor(ed) => self.render_field_editor_modal(ed, p, cx),
            ModalState::EditRow(rs) => self.render_edit_row_modal(rs, p, cx),
            ModalState::InsertRow {
                table,
                columns,
                inputs,
                null_flags,
            } => self.render_insert_row_modal(table, columns, inputs, null_flags, p, cx),
            _ => return None,
        })
    }

    fn render_field_editor_modal(
        &self,
        ed: &FieldEditorState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let null_on = ed.is_null;
        let mode = ed.mode;
        let has_parent_row = ed.return_to_row.is_some();

        let title = match &ed.column_type {
            Some(ty) if !ty.is_empty() => format!(
                "{}  ({ty})",
                tf(Msg::EditFieldTitle, &[("column", &ed.column_name)])
            ),
            _ => tf(Msg::EditFieldTitle, &[("column", &ed.column_name)]),
        };

        // Top mode selector bar + SQL NULL checkbox
        let mode_tabs = h_flex()
            .w_full()
            .gap(px(4.))
            .items_center()
            .children(FieldEditorMode::ALL.into_iter().map(|m| {
                let selected = m == mode;
                let (label, icon) = match m {
                    FieldEditorMode::Text => (t(Msg::EditorModeText), Lucide::FileText),
                    FieldEditorMode::Json => (t(Msg::EditorModeJson), Lucide::Braces),
                    FieldEditorMode::Hex => (t(Msg::EditorModeHex), Lucide::Binary),
                    FieldEditorMode::Image => (t(Msg::EditorModeImage), Lucide::Image),
                    FieldEditorMode::Geometry => (t(Msg::EditorModeGeometry), Lucide::MapPin),
                };
                let btn = Button::new(SharedString::from(format!("fe-mode-{}", m.badge_label())))
                    .xsmall()
                    .selected(selected)
                    .toggled(selected)
                    .icon(Icon::new(icon).size(px(12.)))
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_field_editor_mode(m, window, cx);
                    }));
                if selected {
                    btn.primary()
                } else {
                    btn.ghost()
                }
            }))
            .child(div().flex_1())
            .child(
                Checkbox::new("fe-null")
                    .with_size(CONTROL_SIZE)
                    .label(t(Msg::SqlNull))
                    .checked(null_on)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        if let Some(ModalState::FieldEditor(ed)) = this.modal.as_mut() {
                            ed.is_null = *checked;
                            ed.error = None;
                        }
                        cx.notify();
                    })),
            );

        let body_content: AnyElement = match mode {
            FieldEditorMode::Text => self.render_text_field_body(ed, p, cx),
            FieldEditorMode::Json => self.render_json_field_body(ed, p, cx),
            FieldEditorMode::Hex => self.render_hex_field_body(ed, p, cx),
            FieldEditorMode::Image => self.render_image_field_body(ed, p, cx),
            FieldEditorMode::Geometry => self.render_geometry_field_body(ed, p, cx),
        };

        let body = v_flex()
            .w_full()
            .gap(px(10.))
            .child(mode_tabs)
            .when_some(ed.error.clone(), |el, err| {
                el.child(
                    h_flex()
                        .w_full()
                        .px(px(10.))
                        .py(px(6.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .bg(p.danger_subtle)
                        .border_1()
                        .border_color(p.danger)
                        .child(
                            Icon::new(Lucide::CircleAlert)
                                .size(px(13.))
                                .text_color(p.danger),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(p.danger)
                                .child(err),
                        ),
                )
            })
            .when_some(ed.notice.clone(), |el, msg| {
                el.child(
                    h_flex()
                        .w_full()
                        .px(px(10.))
                        .py(px(5.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .bg(p.surface_subtle)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            Icon::new(Lucide::CircleCheck)
                                .size(px(12.))
                                .text_color(p.success),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(msg),
                        ),
                )
            })
            .child(body_content)
            .into_any_element();

        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("fe-cancel")
                    .outline()
                    .small()
                    .label(t(Msg::Cancel))
                    .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
            )
            .child(
                Button::new("fe-save")
                    .primary()
                    .small()
                    .label(if has_parent_row {
                        t(Msg::ApplyToRow)
                    } else {
                        t(Msg::Save)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.commit_field_editor(window, cx);
                    })),
            )
            .into_any_element();

        modal_shell(title, px(740.), p, cx, body, footer)
    }

    fn render_text_field_body(
        &self,
        ed: &FieldEditorState,
        _p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ta = ed.textarea.clone();
        let null_on = ed.is_null;
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        Button::new("fe-text-load")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Upload).size(px(12.)))
                            .label(t(Msg::LoadFile))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.load_file_into_field_editor(window, cx);
                            })),
                    )
                    .child(
                        Button::new("fe-text-copy")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .label(t(Msg::Copy))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ModalState::FieldEditor(ed)) = &this.modal {
                                    let val = ed.textarea.read(cx).value().to_string();
                                    cx.write_to_clipboard(ClipboardItem::new_string(val));
                                }
                            })),
                    ),
            )
            .child(
                div().h(px(320.)).w_full().child(
                    Textarea::new(&ta)
                        .h(px(320.))
                        .disabled(null_on)
                        .with_size(CONTROL_SIZE),
                ),
            )
            .into_any_element()
    }

    fn render_json_field_body(
        &self,
        ed: &FieldEditorState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ta = ed.textarea.clone();
        let null_on = ed.is_null;
        let raw = ta.read(cx).value().to_string();
        let inspection = inspect_json(&raw);
        let view = ed.json_view;

        let status_bar = if null_on {
            h_flex()
                .w_full()
                .text_xs()
                .text_color(p.null_fg)
                .child("NULL")
                .into_any_element()
        } else if inspection.valid {
            let summary = match (inspection.kind, inspection.entries) {
                (Some(kind), Some(count)) => tf(
                    Msg::JsonValidWithEntries,
                    &[
                        ("kind", kind),
                        ("count", &count.to_string()),
                        ("depth", &inspection.depth.to_string()),
                    ],
                ),
                (Some(kind), None) => tf(
                    Msg::JsonValidStatus,
                    &[("kind", kind), ("depth", &inspection.depth.to_string())],
                ),
                _ => "JSON".into(),
            };
            h_flex()
                .gap(px(5.))
                .items_center()
                .child(
                    Icon::new(Lucide::CircleCheck)
                        .size(px(12.))
                        .text_color(p.success),
                )
                .child(div().text_xs().text_color(p.success).child(summary))
                .into_any_element()
        } else {
            let err_text = tf(
                Msg::JsonInvalidStatus,
                &[("error", inspection.error.as_deref().unwrap_or("invalid"))],
            );
            h_flex()
                .gap(px(5.))
                .items_center()
                .child(
                    Icon::new(Lucide::CircleAlert)
                        .size(px(12.))
                        .text_color(p.danger),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.danger)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(err_text),
                )
                .into_any_element()
        };

        let toolbar = h_flex()
            .w_full()
            .gap(px(4.))
            .items_center()
            .child(
                Button::new("fe-json-src")
                    .xsmall()
                    .selected(view == JsonViewMode::Source)
                    .label(t(Msg::JsonSourceView))
                    .when(view == JsonViewMode::Source, |b| b.primary())
                    .when(view != JsonViewMode::Source, |b| b.outline())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_field_editor_json_view(JsonViewMode::Source, cx);
                    })),
            )
            .child(
                Button::new("fe-json-tree")
                    .xsmall()
                    .selected(view == JsonViewMode::Tree)
                    .disabled(null_on || !inspection.valid)
                    .label(t(Msg::JsonTreeView))
                    .when(view == JsonViewMode::Tree, |b| b.primary())
                    .when(view != JsonViewMode::Tree, |b| b.outline())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_field_editor_json_view(JsonViewMode::Tree, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("fe-json-pretty")
                    .ghost()
                    .xsmall()
                    .disabled(null_on)
                    .icon(Icon::new(Lucide::Braces).size(px(12.)))
                    .label(t(Msg::PrettyJson))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pretty_format_field_editor_json(window, cx);
                    })),
            )
            .child(
                Button::new("fe-json-minify")
                    .ghost()
                    .xsmall()
                    .disabled(null_on)
                    .icon(Icon::new(Lucide::Minimize2).size(px(12.)))
                    .label(t(Msg::MinifyJson))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.minify_field_editor_json(window, cx);
                    })),
            )
            .child(
                Button::new("fe-json-sort")
                    .ghost()
                    .xsmall()
                    .disabled(null_on)
                    .label(t(Msg::SortJsonKeys))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sort_field_editor_json_keys(window, cx);
                    })),
            )
            .child(
                Button::new("fe-json-copy")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::Copy).size(px(12.)))
                    .label(t(Msg::Copy))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(ModalState::FieldEditor(ed)) = &this.modal {
                            let val = ed.textarea.read(cx).value().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                    })),
            );

        let main_area: AnyElement = if view == JsonViewMode::Tree && !null_on {
            match build_json_tree(&raw, 400) {
                Ok(rows) => div()
                    .h(px(300.))
                    .w_full()
                    .rounded(px(6.))
                    .bg(p.code_bg)
                    .border_1()
                    .border_color(p.border)
                    .p(px(8.))
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().gap(px(3.)).children(rows.into_iter().map(
                        |row| {
                            let indent = px((row.depth as f32) * 14.0);
                            h_flex()
                                .w_full()
                                .pl(indent)
                                .gap(px(6.))
                                .items_center()
                                .text_xs()
                                .when_some(row.key, |el, k| {
                                    el.child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.accent)
                                            .child(format!("{k}:")),
                                    )
                                })
                                .child(
                                    div()
                                        .px(px(4.))
                                        .py(px(1.))
                                        .rounded(px(3.))
                                        .bg(p.surface_subtle)
                                        .text_size(px(10.))
                                        .text_color(p.text_muted)
                                        .child(row.type_tag),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_color(p.text)
                                        .child(row.preview),
                                )
                        },
                    )))
                    .into_any_element(),
                Err(e) => div()
                    .h(px(300.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(p.danger)
                    .child(e)
                    .into_any_element(),
            }
        } else {
            div()
                .h(px(300.))
                .w_full()
                .child(
                    Textarea::new(&ta)
                        .h(px(300.))
                        .disabled(null_on)
                        .with_size(CONTROL_SIZE),
                )
                .into_any_element()
        };

        v_flex()
            .w_full()
            .gap(px(8.))
            .child(toolbar)
            .child(main_area)
            .child(status_bar)
            .into_any_element()
    }

    fn render_hex_field_body(
        &self,
        ed: &FieldEditorState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let null_on = ed.is_null;
        let sub = ed.hex_view;
        let ta = ed.textarea.clone();

        let size_str = format_byte_size(ed.raw_bytes.len());
        let hash_short = bytes_sha256_short(&ed.raw_bytes);
        let sig = detect_binary_signature(&ed.raw_bytes);
        let summary = match sig {
            Some(kind) => format!(
                "{kind} • {}",
                tf(
                    Msg::BinarySummary,
                    &[("size", &size_str), ("hash", &hash_short)],
                )
            ),
            None => tf(
                Msg::BinarySummary,
                &[("size", &size_str), ("hash", &hash_short)],
            ),
        };

        let toolbar = h_flex()
            .w_full()
            .gap(px(4.))
            .items_center()
            .children(
                [
                    (HexEditSubMode::HexEdit, t(Msg::HexEditMode)),
                    (HexEditSubMode::HexDump, t(Msg::HexDumpMode)),
                    (HexEditSubMode::Base64, t(Msg::Base64Mode)),
                    (HexEditSubMode::Utf8, t(Msg::Utf8Mode)),
                ]
                .into_iter()
                .map(|(m, label)| {
                    let active = m == sub;
                    let btn = Button::new(SharedString::from(format!("fe-hex-{m:?}")))
                        .xsmall()
                        .selected(active)
                        .label(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_field_editor_hex_submode(m, window, cx);
                        }));
                    if active {
                        btn.primary()
                    } else {
                        btn.outline()
                    }
                }),
            )
            .child(div().flex_1())
            .child(
                Button::new("fe-hex-load")
                    .outline()
                    .xsmall()
                    .icon(Icon::new(Lucide::Upload).size(px(12.)))
                    .label(t(Msg::LoadFile))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.load_file_into_field_editor(window, cx);
                    })),
            )
            .child(
                Button::new("fe-hex-save")
                    .outline()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .icon(Icon::new(Lucide::Download).size(px(12.)))
                    .label(t(Msg::SaveFile))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.export_field_editor_bytes(window, cx);
                    })),
            )
            .child(
                Button::new("fe-hex-clear")
                    .ghost()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .label(t(Msg::ClearValue))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.clear_field_editor_binary(window, cx);
                    })),
            );

        let main_area: AnyElement = if sub == HexEditSubMode::HexDump {
            let lines = format_hex_dump(&ed.raw_bytes, HEX_DUMP_MAX_BYTES);
            let truncated = ed.raw_bytes.len() > HEX_DUMP_MAX_BYTES;
            v_flex()
                .h(px(295.))
                .w_full()
                .rounded(px(6.))
                .bg(p.code_bg)
                .border_1()
                .border_color(p.border)
                .p(px(8.))
                .gap(px(4.))
                .child(
                    div().flex_1().min_h_0().w_full().overflow_y_scrollbar().child(
                        v_flex().w_full().gap(px(2.)).children(lines.into_iter().map(|line| {
                            h_flex()
                                .w_full()
                                .gap(px(12.))
                                .text_size(px(11.))
                                .font_family("Consolas")
                                .child(div().text_color(p.text_muted).child(line.offset))
                                .child(
                                    div()
                                        .text_color(p.text)
                                        .child(format!("{}  {}", line.hex_left, line.hex_right)),
                                )
                                .child(
                                    div()
                                        .text_color(p.accent)
                                        .child(format!("|{}|", line.ascii)),
                                )
                        })),
                    ),
                )
                .when(truncated, |el| {
                    el.child(
                        div().text_size(px(11.)).text_color(p.text_muted).child(tf(
                            Msg::BinaryTruncatedNote,
                            &[
                                ("shown", &format_byte_size(HEX_DUMP_MAX_BYTES)),
                                ("total", &size_str),
                            ],
                        )),
                    )
                })
                .into_any_element()
        } else {
            div()
                .h(px(295.))
                .w_full()
                .child(
                    Textarea::new(&ta)
                        .h(px(295.))
                        .disabled(null_on)
                        .with_size(CONTROL_SIZE),
                )
                .into_any_element()
        };

        let meta_bar = h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .child(div().text_xs().text_color(p.text_secondary).child(summary))
            .child(div().flex_1())
            .child(
                Button::new("fe-copy-hex")
                    .ghost()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .icon(Icon::new(Lucide::Copy).size(px(12.)))
                    .label(t(Msg::CopyHex))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.copy_field_editor_hex(cx);
                    })),
            )
            .child(
                Button::new("fe-copy-b64")
                    .ghost()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .icon(Icon::new(Lucide::Copy).size(px(12.)))
                    .label(t(Msg::CopyBase64))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.copy_field_editor_base64(cx);
                    })),
            );

        v_flex()
            .w_full()
            .gap(px(8.))
            .child(toolbar)
            .child(main_area)
            .child(meta_bar)
            .into_any_element()
    }

    fn render_image_field_body(
        &self,
        ed: &FieldEditorState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let null_on = ed.is_null;
        let info = if null_on {
            None
        } else {
            detect_image_info(&ed.raw_bytes)
        };
        let meta_label = info.map(|i| {
            let size = format_byte_size(i.byte_len);
            match (i.width, i.height) {
                (Some(w), Some(h)) => tf(
                    Msg::ImageMetaSummary,
                    &[
                        ("format", i.format.label()),
                        ("dims", &format!("{w}×{h}")),
                        ("size", &size),
                    ],
                ),
                _ => tf(
                    Msg::ImageMetaSummaryNoDims,
                    &[("format", i.format.label()), ("size", &size)],
                ),
            }
        });

        let toolbar = h_flex()
            .w_full()
            .gap(px(6.))
            .items_center()
            .child(
                Button::new("fe-img-load")
                    .primary()
                    .xsmall()
                    .icon(Icon::new(Lucide::Upload).size(px(12.)))
                    .label(t(Msg::LoadImage))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.load_file_into_field_editor(window, cx);
                    })),
            )
            .child(
                Button::new("fe-img-export")
                    .outline()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .icon(Icon::new(Lucide::Download).size(px(12.)))
                    .label(t(Msg::ExportImage))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.export_field_editor_bytes(window, cx);
                    })),
            )
            .child(
                Button::new("fe-img-clear")
                    .ghost()
                    .xsmall()
                    .disabled(null_on || ed.raw_bytes.is_empty())
                    .label(t(Msg::ClearValue))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.clear_field_editor_binary(window, cx);
                    })),
            )
            .child(div().flex_1())
            .when_some(meta_label, |el, lbl| {
                el.child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(p.surface_subtle)
                        .border_1()
                        .border_color(p.border)
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(lbl),
                )
            });

        let preview: AnyElement = if !null_on {
            if let Some(image) = ed.image_cache.clone() {
                div()
                    .h(px(310.))
                    .w_full()
                    .rounded(px(8.))
                    .bg(p.surface_subtle)
                    .border_1()
                    .border_color(p.border)
                    .p(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        img(image)
                            .max_w_full()
                            .max_h(px(286.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element()
            } else {
                empty_image_placeholder(p)
            }
        } else {
            empty_image_placeholder(p)
        };

        v_flex()
            .w_full()
            .gap(px(8.))
            .child(toolbar)
            .child(preview)
            .into_any_element()
    }

    fn render_geometry_field_body(
        &self,
        ed: &FieldEditorState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let null_on = ed.is_null;
        let fmt = ed.geom_format;
        let ta = ed.textarea.clone();
        let srid_inp = ed.geom_srid.clone();
        let raw = ta.read(cx).value().to_string();

        let parsed: Result<ParsedGeometry, String> = if null_on || raw.trim().is_empty() {
            Err(String::new())
        } else {
            match fmt {
                GeometryEditFormat::Wkt => parse_geometry_text(&raw).map(|(_, g)| g),
                GeometryEditFormat::GeoJson => geojson_to_geometry(&raw),
            }
        };

        let toolbar = h_flex()
            .w_full()
            .gap(px(6.))
            .items_center()
            .child(
                Button::new("fe-geom-wkt")
                    .xsmall()
                    .selected(fmt == GeometryEditFormat::Wkt)
                    .label(t(Msg::GeometryWkt))
                    .when(fmt == GeometryEditFormat::Wkt, |b| b.primary())
                    .when(fmt != GeometryEditFormat::Wkt, |b| b.outline())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_field_editor_geom_format(GeometryEditFormat::Wkt, window, cx);
                    })),
            )
            .child(
                Button::new("fe-geom-geojson")
                    .xsmall()
                    .selected(fmt == GeometryEditFormat::GeoJson)
                    .label(t(Msg::GeometryGeoJson))
                    .when(fmt == GeometryEditFormat::GeoJson, |b| b.primary())
                    .when(fmt != GeometryEditFormat::GeoJson, |b| b.outline())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_field_editor_geom_format(GeometryEditFormat::GeoJson, window, cx);
                    })),
            )
            .child(div().w(px(8.)))
            .child(
                div()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(t(Msg::GeometrySrid)),
            )
            .child(
                div()
                    .w(px(76.))
                    .child(Input::new(&srid_inp).with_size(CONTROL_SIZE).disabled(null_on)),
            )
            .children(["0", "4326", "3857"].into_iter().map(|preset| {
                Button::new(SharedString::from(format!("fe-srid-{preset}")))
                    .ghost()
                    .xsmall()
                    .disabled(null_on)
                    .label(preset)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_field_editor_geom_srid(preset, window, cx);
                    }))
            }))
            .child(div().flex_1())
            .child(
                Button::new("fe-geom-copy")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::Copy).size(px(12.)))
                    .label(t(Msg::Copy))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(ModalState::FieldEditor(ed)) = &this.modal {
                            let val = ed.textarea.read(cx).value().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                    })),
            );

        let templates = h_flex()
            .w_full()
            .gap(px(4.))
            .items_center()
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(p.text_muted)
                    .child(t(Msg::GeometryTemplates)),
            )
            .children(
                [
                    ("POINT", "POINT(116.397 39.908)"),
                    ("LINESTRING", "LINESTRING(0 0, 5 8, 12 3)"),
                    ("POLYGON", "POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))"),
                    ("MULTIPOINT", "MULTIPOINT((0 0), (5 5), (10 2))"),
                ]
                .into_iter()
                .map(|(lbl, wkt)| {
                    Button::new(SharedString::from(format!("fe-gtpl-{lbl}")))
                        .ghost()
                        .xsmall()
                        .label(lbl)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_field_editor_geom_template(wkt, window, cx);
                        }))
                }),
            );

        let preview_panel: AnyElement = match &parsed {
            Ok(geom) => render_geometry_canvas(geom.clone(), p),
            Err(_) => div()
                .h(px(260.))
                .w_full()
                .rounded(px(6.))
                .bg(p.surface_subtle)
                .border_1()
                .border_color(p.border)
                .px(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(p.text_muted)
                        .text_center()
                        .child(t(Msg::GeometryPreviewEmpty)),
                )
                .into_any_element(),
        };

        let status_line: AnyElement = if null_on {
            div()
                .text_xs()
                .text_color(p.null_fg)
                .child("NULL")
                .into_any_element()
        } else {
            match &parsed {
                Ok(geom) => {
                    let st = geom.stats();
                    let bbox_str = match st.bbox {
                        Some((x0, y0, x1, y1)) => format!("{x0:.4}, {y0:.4} ~ {x1:.4}, {y1:.4}"),
                        None => "—".into(),
                    };
                    h_flex()
                        .gap(px(5.))
                        .items_center()
                        .child(
                            Icon::new(Lucide::CircleCheck)
                                .size(px(12.))
                                .text_color(p.success),
                        )
                        .child(div().text_xs().text_color(p.success).child(tf(
                            Msg::GeometryValidSummary,
                            &[
                                ("kind", st.kind_label),
                                ("points", &st.point_count.to_string()),
                                ("bbox", &bbox_str),
                            ],
                        )))
                        .into_any_element()
                }
                Err(err) if !err.is_empty() => h_flex()
                    .gap(px(5.))
                    .items_center()
                    .child(
                        Icon::new(Lucide::CircleAlert)
                            .size(px(12.))
                            .text_color(p.danger),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.danger)
                            .child(tf(Msg::GeometryInvalidStatus, &[("error", err)])),
                    )
                    .into_any_element(),
                Err(_) => div().into_any_element(),
            }
        };

        v_flex()
            .w_full()
            .gap(px(8.))
            .child(toolbar)
            .child(templates)
            .child(
                h_flex()
                    .w_full()
                    .gap(px(10.))
                    .items_start()
                    .child(
                        div().flex_1().min_w_0().h(px(260.)).child(
                            Textarea::new(&ta)
                                .h(px(260.))
                                .disabled(null_on)
                                .with_size(CONTROL_SIZE),
                        ),
                    )
                    .child(div().w(px(270.)).flex_shrink_0().child(preview_panel)),
            )
            .child(status_line)
            .into_any_element()
    }

    // ─── Single Row & Batch Multi-Row Editor Modal ─────────────────────────

    fn render_edit_row_modal(
        &self,
        rs: &RowEditorModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_batch = rs.row_indexes.len() > 1;
        let row_count = rs.row_indexes.len();
        let title = if is_batch {
            tf(
                Msg::BatchEditRowsTitle,
                &[("count", &row_count.to_string()), ("table", &rs.table)],
            )
        } else {
            let display_row = rs.page_offset + rs.row_indexes.first().copied().unwrap_or(0) + 1;
            tf(
                Msg::EditRowTitle,
                &[("row", &display_row.to_string()), ("table", &rs.table)],
            )
        };

        let filter_query = read_input_val(&rs.filter_input, cx).to_ascii_lowercase();
        let changed_count = rs
            .fields
            .iter()
            .filter(|f| Self::row_editor_field_is_modified(f, is_batch, cx))
            .count();

        let status_badge = if changed_count == 0 {
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child(t(Msg::NoColumnsChanged))
                .into_any_element()
        } else {
            let msg = if is_batch {
                tf(
                    Msg::BatchColumnsSelected,
                    &[
                        ("count", &changed_count.to_string()),
                        ("rows", &row_count.to_string()),
                    ],
                )
            } else {
                tf(
                    Msg::ChangedColumnsCount,
                    &[("count", &changed_count.to_string())],
                )
            };
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .bg(p.selected_bg)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .child(msg)
                .into_any_element()
        };

        let field_rows: Vec<AnyElement> = rs
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                filter_query.is_empty()
                    || f.name.to_ascii_lowercase().contains(&filter_query)
                    || f.data_type.to_ascii_lowercase().contains(&filter_query)
            })
            .map(|(idx, field)| {
                let is_mod = Self::row_editor_field_is_modified(field, is_batch, cx);
                let is_null = field.is_null;
                let inp = field.input.clone();
                let show_rich = field.rich_value.is_some()
                    || (!is_null && field.editor_mode != FieldEditorMode::Text);

                let mode_icon = match field.editor_mode {
                    FieldEditorMode::Json => Lucide::Braces,
                    FieldEditorMode::Hex => Lucide::Binary,
                    FieldEditorMode::Image => Lucide::Image,
                    FieldEditorMode::Geometry => Lucide::MapPin,
                    FieldEditorMode::Text => Lucide::Maximize2,
                };

                let value_control: AnyElement = if show_rich && !is_null {
                    let current_wv = Self::row_editor_field_write_value(field, cx);
                    let summary = summarize_write_value(&current_wv);
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px(px(8.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(5.))
                        .bg(p.surface_subtle)
                        .border_1()
                        .border_color(if is_mod { p.accent } else { p.border })
                        .cursor_pointer()
                        .id(SharedString::from(format!("re-rich-{idx}")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_field_editor_from_row(idx, window, cx);
                        }))
                        .child(
                            div()
                                .px(px(4.))
                                .py(px(1.))
                                .rounded(px(3.))
                                .bg(p.selected_bg)
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent)
                                .child(field.editor_mode.badge_label()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(p.text)
                                .child(summary),
                        )
                        .into_any_element()
                } else {
                    Input::new(&inp)
                        .with_size(CONTROL_SIZE)
                        .disabled(is_null)
                        .into_any_element()
                };

                let type_tag = if field.primary_key {
                    if field.data_type.is_empty() {
                        "PRI".into()
                    } else {
                        format!("PRI · {}", field.data_type)
                    }
                } else {
                    field.data_type.clone()
                };

                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .when(is_mod, |el| el.bg(p.surface_subtle))
                    .when(is_batch, |el| {
                        el.child(
                            Checkbox::new(SharedString::from(format!("re-apply-{idx}")))
                                .with_size(CONTROL_SIZE)
                                .checked(is_mod)
                                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                        if let Some(f) = rs.fields.get_mut(idx) {
                                            f.modified = *checked;
                                        }
                                        rs.error = None;
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!is_batch, |el| {
                        el.child(
                            div()
                                .size(px(6.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(if is_mod { p.accent } else { rgba(0x00000000) }),
                        )
                    })
                    .child(
                        v_flex()
                            .w(px(158.))
                            .flex_shrink_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_weight(if is_mod || field.primary_key {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_mod { p.accent } else { p.text })
                                    .child(field.name.clone()),
                            )
                            .when(!type_tag.is_empty(), |el| {
                                el.child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(10.))
                                        .text_color(p.text_muted)
                                        .child(type_tag),
                                )
                            }),
                    )
                    .child(div().flex_1().min_w_0().child(value_control))
                    .child(
                        Button::new(SharedString::from(format!("re-ed-{idx}")))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(mode_icon).size(px(12.)))
                            .tooltip(t(Msg::OpenFieldEditor))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_field_editor_from_row(idx, window, cx);
                            })),
                    )
                    .child(
                        Checkbox::new(SharedString::from(format!("re-null-{idx}")))
                            .with_size(CONTROL_SIZE)
                            .label("NULL")
                            .checked(is_null)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                    if let Some(f) = rs.fields.get_mut(idx) {
                                        f.is_null = *checked;
                                        if is_batch {
                                            f.modified = true;
                                        }
                                    }
                                    rs.error = None;
                                }
                                cx.notify();
                            })),
                    )
                    .when(!is_batch && is_mod, |el| {
                        el.child(
                            Button::new(SharedString::from(format!("re-rev-{idx}")))
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::RotateCcw).size(px(11.)))
                                .tooltip(t(Msg::RevertField))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.revert_row_editor_field(idx, window, cx);
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let sql_preview_box: Option<AnyElement> = if rs.show_sql_preview {
            let preview_text = self
                .active_tab()
                .session
                .as_ref()
                .map(|s| match Self::build_row_editor_sql(s, rs, cx) {
                    Ok((stmts, _)) => stmts.join(";\n") + ";",
                    Err(e) => format!("-- {e}"),
                })
                .unwrap_or_default();
            Some(
                div()
                    .w_full()
                    .max_h(px(110.))
                    .rounded(px(6.))
                    .bg(p.code_bg)
                    .border_1()
                    .border_color(p.border)
                    .p(px(8.))
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_family("Consolas")
                            .text_color(p.text_secondary)
                            .child(preview_text),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let body = v_flex()
            .w_full()
            .gap(px(8.))
            .when(is_batch, |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(t(Msg::BatchEditHint)),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div().w(px(210.)).child(
                            Input::new(&rs.filter_input)
                                .with_size(CONTROL_SIZE)
                                .cleanable(true),
                        ),
                    )
                    .child(status_badge)
                    .child(div().flex_1())
                    .child(
                        Button::new("re-toggle-sql")
                            .ghost()
                            .xsmall()
                            .selected(rs.show_sql_preview)
                            .icon(Icon::new(Lucide::Code).size(px(12.)))
                            .label(t(Msg::PreviewSql))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                    rs.show_sql_preview = !rs.show_sql_preview;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .when_some(rs.error.clone(), |el, err| {
                el.child(
                    h_flex()
                        .w_full()
                        .px(px(10.))
                        .py(px(6.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .bg(p.danger_subtle)
                        .border_1()
                        .border_color(p.danger)
                        .child(
                            Icon::new(Lucide::CircleAlert)
                                .size(px(13.))
                                .text_color(p.danger),
                        )
                        .child(div().flex_1().text_xs().text_color(p.danger).child(err)),
                )
            })
            .child(
                div()
                    .max_h(if rs.show_sql_preview { px(270.) } else { px(380.) })
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().gap(px(5.)).pr(px(6.)).children(field_rows)),
            )
            .when_some(sql_preview_box, |el, preview| el.child(preview))
            .into_any_element();

        let save_label: SharedString = if is_batch {
            tf(Msg::ApplyBatchChanges, &[("rows", &row_count.to_string())]).into()
        } else if changed_count > 0 {
            tf(
                Msg::SaveRowChanges,
                &[("count", &changed_count.to_string())],
            )
            .into()
        } else {
            t(Msg::Save)
        };

        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("re-cancel")
                    .outline()
                    .small()
                    .label(t(Msg::Cancel))
                    .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
            )
            .child(
                Button::new("re-save")
                    .primary()
                    .small()
                    .disabled(changed_count == 0)
                    .label(save_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.commit_edit_row(window, cx);
                    })),
            )
            .into_any_element();

        modal_shell(title, px(720.), p, cx, body, footer)
    }

    fn render_insert_row_modal(
        &self,
        table: &str,
        columns: &[String],
        inputs: &[Entity<gpui_kit::component::input::InputState>],
        null_flags: &[bool],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<AnyElement> = columns
            .iter()
            .enumerate()
            .map(|(idx, col)| {
                let is_null = null_flags.get(idx).copied().unwrap_or(false);
                let inp = inputs[idx].clone();
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .w(px(130.))
                            .flex_shrink_0()
                            .text_right()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(col.clone()),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&inp).with_size(CONTROL_SIZE).disabled(is_null),
                        ),
                    )
                    .child(
                        Checkbox::new(SharedString::from(format!("ins-null-{idx}")))
                            .with_size(CONTROL_SIZE)
                            .label("NULL")
                            .checked(is_null)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if let Some(ModalState::InsertRow { null_flags, .. }) =
                                    this.modal.as_mut()
                                {
                                    if let Some(f) = null_flags.get_mut(idx) {
                                        *f = *checked;
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();

        modal_shell(
            tf(Msg::InsertRowTitle, &[("table", table)]),
            px(520.),
            p,
            cx,
            div()
                .max_h(px(360.))
                .w_full()
                .overflow_y_scrollbar()
                .child(v_flex().w_full().gap(px(7.)).pr(px(6.)).children(rows))
                .into_any_element(),
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("ins-cancel")
                        .outline()
                        .small()
                        .label(t(Msg::Cancel))
                        .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                )
                .child(
                    Button::new("ins-submit")
                        .primary()
                        .small()
                        .label(t(Msg::InsertRow))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.commit_insert_row(window, cx);
                        })),
                )
                .into_any_element(),
        )
    }
}

fn empty_image_placeholder(p: Palette) -> AnyElement {
    div()
        .h(px(310.))
        .w_full()
        .rounded(px(8.))
        .bg(p.surface_subtle)
        .border_1()
        .border_color(p.border)
        .p(px(20.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .items_center()
        .justify_center()
        .child(
            Icon::new(Lucide::Image)
                .size(px(28.))
                .text_color(p.text_muted),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child(t(Msg::NoImageData)),
        )
        .into_any_element()
}

/// Interactive-free 2D vector preview canvas for parsed WKT / GeoJSON / PG geometries.
fn render_geometry_canvas(geom: ParsedGeometry, p: Palette) -> AnyElement {
    let stats = geom.stats();
    let bbox = stats.bbox;
    let stroke_color = p.accent;
    let mut fill_color = p.accent;
    fill_color.a = 0.22;
    let grid_color = p.hairline;

    div()
        .h(px(260.))
        .w_full()
        .rounded(px(6.))
        .bg(p.code_bg)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds, _, window, _cx| {
                    let pad = 18.0_f32;
                    let w = (f32::from(bounds.size.width) - pad * 2.0).max(1.0);
                    let h = (f32::from(bounds.size.height) - pad * 2.0).max(1.0);
                    let ox = f32::from(bounds.origin.x) + pad;
                    let oy = f32::from(bounds.origin.y) + pad;

                    // Subtle 4x4 reference grid
                    for step in 0..=4 {
                        let frac = step as f32 / 4.0;
                        let gx = ox + w * frac;
                        let mut vb = PathBuilder::stroke(px(1.));
                        vb.move_to(point(px(gx), px(oy)));
                        vb.line_to(point(px(gx), px(oy + h)));
                        if let Ok(path) = vb.build() {
                            window.paint_path(path, grid_color);
                        }
                        let gy = oy + h * frac;
                        let mut hb = PathBuilder::stroke(px(1.));
                        hb.move_to(point(px(ox), px(gy)));
                        hb.line_to(point(px(ox + w), px(gy)));
                        if let Ok(path) = hb.build() {
                            window.paint_path(path, grid_color);
                        }
                    }

                    let Some((min_x, min_y, max_x, max_y)) = bbox else {
                        return;
                    };
                    let span_x = (max_x - min_x).abs();
                    let span_y = (max_y - min_y).abs();
                    let scale = if span_x < 1e-12 && span_y < 1e-12 {
                        1.0
                    } else {
                        let sx = if span_x > 1e-12 {
                            w as f64 / span_x
                        } else {
                            f64::INFINITY
                        };
                        let sy = if span_y > 1e-12 {
                            h as f64 / span_y
                        } else {
                            f64::INFINITY
                        };
                        sx.min(sy)
                    };
                    let used_w = if span_x < 1e-12 { 0.0 } else { span_x * scale };
                    let used_h = if span_y < 1e-12 { 0.0 } else { span_y * scale };
                    let extra_x = ((w as f64 - used_w) * 0.5) as f32;
                    let extra_y = ((h as f64 - used_h) * 0.5) as f32;

                    let project = |(x, y): (f64, f64)| -> Point<Pixels> {
                        let px_x = if span_x < 1e-12 {
                            ox + w * 0.5
                        } else {
                            ox + extra_x + ((x - min_x) * scale) as f32
                        };
                        let px_y = if span_y < 1e-12 {
                            oy + h * 0.5
                        } else {
                            // Invert Y so north/positive Y points upward.
                            oy + h - extra_y - ((y - min_y) * scale) as f32
                        };
                        point(px(px_x), px(px_y))
                    };

                    paint_geometry_recursive(
                        &geom,
                        &project,
                        stroke_color.into(),
                        fill_color.into(),
                        window,
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn paint_geometry_recursive(
    geom: &ParsedGeometry,
    project: &impl Fn((f64, f64)) -> Point<Pixels>,
    stroke: Hsla,
    fill: Hsla,
    window: &mut Window,
) {
    match geom {
        ParsedGeometry::Point(x, y) => paint_dot(project((*x, *y)), stroke, window),
        ParsedGeometry::MultiPoint(pts) => {
            for &pt in pts {
                paint_dot(project(pt), stroke, window);
            }
        }
        ParsedGeometry::LineString(pts) => {
            paint_polyline(pts, false, project, stroke, fill, window);
        }
        ParsedGeometry::MultiLineString(lines) => {
            for line in lines {
                paint_polyline(line, false, project, stroke, fill, window);
            }
        }
        ParsedGeometry::Polygon(rings) => {
            for ring in rings {
                paint_polyline(ring, true, project, stroke, fill, window);
            }
        }
        ParsedGeometry::MultiPolygon(polys) => {
            for poly in polys {
                for ring in poly {
                    paint_polyline(ring, true, project, stroke, fill, window);
                }
            }
        }
        ParsedGeometry::GeometryCollection(items) => {
            for item in items {
                paint_geometry_recursive(item, project, stroke, fill, window);
            }
        }
    }
}

fn paint_dot(center: Point<Pixels>, color: Hsla, window: &mut Window) {
    let r = px(4.0);
    let bounds = Bounds::new(
        point(center.x - r, center.y - r),
        size(px(8.0), px(8.0)),
    );
    window.paint_quad(gpui_kit::fill(bounds, color).corner_radii(px(4.0)));
}

fn paint_polyline(
    pts: &[(f64, f64)],
    closed_fill: bool,
    project: &impl Fn((f64, f64)) -> Point<Pixels>,
    stroke: Hsla,
    fill: Hsla,
    window: &mut Window,
) {
    if pts.is_empty() {
        return;
    }
    if pts.len() == 1 {
        paint_dot(project(pts[0]), stroke, window);
        return;
    }
    if closed_fill && pts.len() >= 3 {
        let mut fb = PathBuilder::fill();
        fb.move_to(project(pts[0]));
        for &pt in &pts[1..] {
            fb.line_to(project(pt));
        }
        fb.close();
        if let Ok(path) = fb.build() {
            window.paint_path(path, fill);
        }
    }
    let mut sb = PathBuilder::stroke(px(2.0));
    sb.move_to(project(pts[0]));
    for &pt in &pts[1..] {
        sb.line_to(project(pt));
    }
    if closed_fill {
        sb.close();
    }
    if let Ok(path) = sb.build() {
        window.paint_path(path, stroke);
    }
    // Paint vertices when count is moderate so points stay crisp and readable.
    if pts.len() <= 64 {
        for &pt in pts {
            let c = project(pt);
            let r = px(2.5);
            let bounds = Bounds::new(point(c.x - r, c.y - r), size(px(5.0), px(5.0)));
            window.paint_quad(gpui_kit::fill(bounds, stroke).corner_radii(px(2.5)));
        }
    }
}
