//! Field editor modal actions.

use crate::gui::field_editors::{
    detect_field_editor_mode, detect_image_info, encode_base64, extract_geometry_from_value,
    extract_image_bytes, format_byte_size, format_hex_spaced, geojson_to_geometry,
    geometry_to_geojson, geometry_to_wkt, image_bytes_to_write_value, inspect_json,
    is_binary_column_type, minify_json, parse_geometry_text,
    parse_hex_input, pretty_json, sort_json_keys, FieldEditorMode, ImageStorageKind,
};
use crate::gui::root::{new_input, new_textarea, read_input_val, set_input_val, AceApp};
use crate::gui::runtime::{
    default_export_dir, tokio_rt,
};
use crate::gui::state::{
    FieldEditorState, GeometryEditFormat, HexEditSubMode, JsonViewMode, ModalState, RowEditorModalState,
};
use crate::i18n::{t, tf, Msg};
use ace_core::Value;
use ace_sql::CellWriteValue;
use gpui_kit::*;
use std::sync::Arc;


impl AceApp {
    pub(crate) fn make_image_cache(bytes: &[u8]) -> Option<Arc<gpui_kit::Image>> {
        let info = detect_image_info(bytes)?;
        Some(Arc::new(gpui_kit::Image::from_bytes(
            info.format.to_gpui_format(),
            bytes.to_vec(),
        )))
    }

    pub(crate) fn build_field_editor_state(
        &mut self,
        row: usize,
        col: usize,
        column_name: String,
        column_type: Option<String>,
        value: Value,
        forced_mode: Option<FieldEditorMode>,
        return_to_row: Option<Box<RowEditorModalState>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldEditorState {
        let is_null = value.is_null();
        let mode =
            forced_mode.unwrap_or_else(|| detect_field_editor_mode(&value, column_type.as_deref()));

        let mut raw_bytes: Vec<u8> = match &value {
            Value::Bytes(b) => b.clone(),
            Value::String(s) => s.as_bytes().to_vec(),
            Value::Json(j) => j.to_string().into_bytes(),
            Value::Null => Vec::new(),
            other => other.to_string().into_bytes(),
        };
        let mut image_storage = if column_type
            .as_deref()
            .is_some_and(|t| is_binary_column_type(&t.to_ascii_lowercase()))
        {
            ImageStorageKind::RawBytes
        } else {
            ImageStorageKind::RawBytes
        };
        if let Some((img_bytes, storage)) = extract_image_bytes(&value) {
            raw_bytes = img_bytes;
            image_storage = storage;
        }
        let image_cache = Self::make_image_cache(&raw_bytes);

        let mut hex_view = HexEditSubMode::HexEdit;
        let mut srid_text = String::new();
        let initial_text = match mode {
            FieldEditorMode::Json => match &value {
                Value::Null => String::new(),
                Value::Json(j) => serde_json::to_string_pretty(j).unwrap_or_else(|_| j.to_string()),
                Value::String(s) => pretty_json(s).unwrap_or_else(|_| s.clone()),
                other => other.to_string(),
            },
            FieldEditorMode::Hex => {
                if raw_bytes.len() > 65_536 {
                    hex_view = HexEditSubMode::HexDump;
                    String::new()
                } else {
                    format_hex_spaced(&raw_bytes)
                }
            }
            FieldEditorMode::Image => String::new(),
            FieldEditorMode::Geometry => {
                let (wkt, srid, _) = extract_geometry_from_value(&value);
                if let Some(id) = srid {
                    srid_text = id.to_string();
                }
                wkt
            }
            FieldEditorMode::Text => match &value {
                Value::Null => String::new(),
                Value::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
                other => other.to_string(),
            },
        };

        let textarea = new_textarea(window, cx, initial_text, t(Msg::FieldValue));
        let geom_srid = new_input(window, cx, srid_text, "0 / 4326", false);

        if return_to_row.is_none() {
            self._modal_subscriptions.clear();
        }
        let ta_sub = cx.subscribe_in(
            &textarea,
            window,
            |this, _, ev: &gpui_kit::component::input::InputEvent, _, cx| {
                if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                    if let Some(ModalState::FieldEditor(ed)) = this.modal.as_mut() {
                        ed.error = None;
                    }
                    cx.notify();
                }
            },
        );
        let srid_sub = cx.subscribe_in(
            &geom_srid,
            window,
            |this, _, ev: &gpui_kit::component::input::InputEvent, _, cx| {
                if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                    if let Some(ModalState::FieldEditor(ed)) = this.modal.as_mut() {
                        ed.error = None;
                    }
                    cx.notify();
                }
            },
        );
        self.bind_modal_sub(ta_sub);
        self.bind_modal_sub(srid_sub);

        FieldEditorState {
            row,
            col,
            column_name,
            column_type,
            mode,
            is_null,
            textarea,
            json_view: JsonViewMode::Source,
            raw_bytes,
            hex_view,
            image_storage,
            image_cache,
            geom_format: GeometryEditFormat::Wkt,
            geom_srid,
            error: None,
            notice: None,
            return_to_row,
        }
    }

    pub(crate) fn open_selected_cell_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((row, col, col_name, col_type, val)) =
            self.active_tab().session.as_ref().and_then(|s| {
                let (row, col) = s.selected_cell?;
                let col_name = s
                    .content_columns
                    .get(col)
                    .cloned()
                    .unwrap_or_else(|| format!("col_{col}"));
                let col_type = Self::column_type_for(s, col);
                let val = Self::raw_cell_value(s, row, col, cx);
                Some((row, col, col_name, col_type, val))
            })
        else {
            return;
        };

        let state = self
            .build_field_editor_state(row, col, col_name, col_type, val, None, None, window, cx);
        self.modal = Some(ModalState::FieldEditor(Box::new(state)));
        cx.notify();
    }

    pub(crate) fn sync_hex_buffer_from_textarea(&mut self, cx: &App) -> Result<(), String> {
        let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() else {
            return Ok(());
        };
        if ed.mode != FieldEditorMode::Hex || ed.is_null {
            return Ok(());
        }
        match ed.hex_view {
            HexEditSubMode::HexDump => Ok(()),
            HexEditSubMode::HexEdit => {
                let raw = ed.textarea.read(cx).value().to_string();
                let bytes = parse_hex_input(&raw)
                    .map_err(|e| tf(Msg::HexInvalidError, &[("error", &e)]))?;
                ed.raw_bytes = bytes;
                ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
                Ok(())
            }
            HexEditSubMode::Base64 => {
                let raw = ed.textarea.read(cx).value().to_string();
                let bytes = crate::gui::field_editors::decode_base64(&raw)
                    .map_err(|e| tf(Msg::Base64InvalidError, &[("error", &e)]))?;
                ed.raw_bytes = bytes;
                ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
                Ok(())
            }
            HexEditSubMode::Utf8 => {
                let raw = ed.textarea.read(cx).value().to_string();
                ed.raw_bytes = raw.into_bytes();
                ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
                Ok(())
            }
        }
    }

    pub(crate) fn switch_field_editor_mode(
        &mut self,
        target: FieldEditorMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => ed.mode,
            _ => return,
        };
        if current == target {
            return;
        }
        // Best-effort sync out of current mode into raw_bytes/textarea.
        if current == FieldEditorMode::Hex {
            let _ = self.sync_hex_buffer_from_textarea(cx);
        } else if matches!(
            current,
            FieldEditorMode::Text | FieldEditorMode::Json | FieldEditorMode::Geometry
        ) {
            if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                let text = ed.textarea.read(cx).value().to_string();
                if !text.is_empty() || ed.raw_bytes.is_empty() {
                    if let Some((img_bytes, storage)) =
                        extract_image_bytes(&Value::String(text.clone()))
                    {
                        ed.raw_bytes = img_bytes;
                        ed.image_storage = storage;
                    } else {
                        ed.raw_bytes = text.into_bytes();
                    }
                    ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
                }
            }
        }

        let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() else {
            return;
        };
        ed.mode = target;
        ed.error = None;
        ed.notice = None;
        let ta = ed.textarea.clone();
        let srid_inp = ed.geom_srid.clone();

        match target {
            FieldEditorMode::Text => {
                let text = String::from_utf8_lossy(&ed.raw_bytes).into_owned();
                ta.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            FieldEditorMode::Json => {
                let raw = String::from_utf8_lossy(&ed.raw_bytes).into_owned();
                let formatted = pretty_json(&raw).unwrap_or(raw);
                ed.json_view = JsonViewMode::Source;
                ta.update(cx, |s, cx| s.set_value(formatted, window, cx));
            }
            FieldEditorMode::Hex => {
                if ed.raw_bytes.len() > 65_536 {
                    ed.hex_view = HexEditSubMode::HexDump;
                } else {
                    ed.hex_view = HexEditSubMode::HexEdit;
                    let hex_str = format_hex_spaced(&ed.raw_bytes);
                    ta.update(cx, |s, cx| s.set_value(hex_str, window, cx));
                }
            }
            FieldEditorMode::Image => {
                ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
            }
            FieldEditorMode::Geometry => {
                ed.geom_format = GeometryEditFormat::Wkt;
                let probe_val = if std::str::from_utf8(&ed.raw_bytes).is_ok() {
                    Value::String(String::from_utf8_lossy(&ed.raw_bytes).into_owned())
                } else {
                    Value::Bytes(ed.raw_bytes.clone())
                };
                let (wkt, srid, _) = extract_geometry_from_value(&probe_val);
                ta.update(cx, |s, cx| s.set_value(wkt, window, cx));
                if let Some(id) = srid {
                    set_input_val(&srid_inp, id.to_string(), window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn set_field_editor_json_view(
        &mut self,
        view: JsonViewMode,
        cx: &mut Context<Self>,
    ) {
        if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
            ed.json_view = view;
            ed.error = None;
            cx.notify();
        }
    }

    pub(crate) fn pretty_format_field_editor_json(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ta = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => ed.textarea.clone(),
            _ => return,
        };
        let raw = ta.read(cx).value().to_string();
        match pretty_json(&raw) {
            Ok(pretty) => {
                ta.update(cx, |s, cx| s.set_value(pretty, window, cx));
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = None;
                }
            }
            Err(e) => {
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = Some(tf(Msg::JsonInvalidStatus, &[("error", &e)]));
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn minify_field_editor_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ta = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => ed.textarea.clone(),
            _ => return,
        };
        let raw = ta.read(cx).value().to_string();
        match minify_json(&raw) {
            Ok(compact) => {
                ta.update(cx, |s, cx| s.set_value(compact, window, cx));
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = None;
                }
            }
            Err(e) => {
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = Some(tf(Msg::JsonInvalidStatus, &[("error", &e)]));
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn sort_field_editor_json_keys(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ta = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => ed.textarea.clone(),
            _ => return,
        };
        let raw = ta.read(cx).value().to_string();
        match sort_json_keys(&raw) {
            Ok(sorted) => {
                ta.update(cx, |s, cx| s.set_value(sorted, window, cx));
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = None;
                }
            }
            Err(e) => {
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = Some(tf(Msg::JsonInvalidStatus, &[("error", &e)]));
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn set_field_editor_hex_submode(
        &mut self,
        target: HexEditSubMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.sync_hex_buffer_from_textarea(cx) {
            if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                ed.error = Some(err);
            }
            cx.notify();
            return;
        }
        let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() else {
            return;
        };
        ed.hex_view = target;
        ed.error = None;
        let ta = ed.textarea.clone();
        match target {
            HexEditSubMode::HexEdit => {
                let slice = &ed.raw_bytes[..ed.raw_bytes.len().min(65_536)];
                let text = format_hex_spaced(slice);
                ta.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            HexEditSubMode::HexDump => {}
            HexEditSubMode::Base64 => {
                let slice = &ed.raw_bytes[..ed.raw_bytes.len().min(131_072)];
                let text = encode_base64(slice);
                ta.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            HexEditSubMode::Utf8 => {
                let slice = &ed.raw_bytes[..ed.raw_bytes.len().min(131_072)];
                let text = String::from_utf8_lossy(slice).into_owned();
                ta.update(cx, |s, cx| s.set_value(text, window, cx));
            }
        }
        cx.notify();
    }

    pub(crate) fn load_file_into_field_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prompt = match &self.modal {
            Some(ModalState::FieldEditor(ed)) if ed.mode == FieldEditorMode::Image => {
                t(Msg::LoadImage)
            }
            Some(ModalState::FieldEditor(_)) => t(Msg::LoadFile),
            _ => return,
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = receiver.await else {
                return;
            };
            let Some(picked) = paths.pop() else {
                return;
            };
            let file_name = picked
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            let read_res = tokio_rt()
                .spawn(async move { tokio::fs::read(&picked).await })
                .await
                .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())));

            this.update_in(cx, |this, window, cx| {
                let Some(ModalState::FieldEditor(ed)) = this.modal.as_mut() else {
                    return;
                };
                match read_res {
                    Ok(bytes) => {
                        let size_str = format_byte_size(bytes.len());
                        ed.raw_bytes = bytes;
                        ed.is_null = false;
                        ed.error = None;
                        ed.notice = Some(tf(
                            Msg::FileLoadedNotice,
                            &[("size", &size_str), ("name", &file_name)],
                        ));
                        ed.image_cache = Self::make_image_cache(&ed.raw_bytes);
                        let ta = ed.textarea.clone();
                        match ed.mode {
                            FieldEditorMode::Hex => {
                                if ed.raw_bytes.len() > 65_536 {
                                    ed.hex_view = HexEditSubMode::HexDump;
                                } else {
                                    match ed.hex_view {
                                        HexEditSubMode::HexEdit => {
                                            let s = format_hex_spaced(&ed.raw_bytes);
                                            ta.update(cx, |st, cx| st.set_value(s, window, cx));
                                        }
                                        HexEditSubMode::Base64 => {
                                            let s = encode_base64(&ed.raw_bytes);
                                            ta.update(cx, |st, cx| st.set_value(s, window, cx));
                                        }
                                        HexEditSubMode::Utf8 => {
                                            let s =
                                                String::from_utf8_lossy(&ed.raw_bytes).into_owned();
                                            ta.update(cx, |st, cx| st.set_value(s, window, cx));
                                        }
                                        HexEditSubMode::HexDump => {}
                                    }
                                }
                            }
                            FieldEditorMode::Image => {}
                            FieldEditorMode::Json => {
                                let s = String::from_utf8_lossy(&ed.raw_bytes).into_owned();
                                let formatted = pretty_json(&s).unwrap_or(s);
                                ta.update(cx, |st, cx| st.set_value(formatted, window, cx));
                            }
                            FieldEditorMode::Geometry => {
                                let probe = if std::str::from_utf8(&ed.raw_bytes).is_ok() {
                                    Value::String(
                                        String::from_utf8_lossy(&ed.raw_bytes).into_owned(),
                                    )
                                } else {
                                    Value::Bytes(ed.raw_bytes.clone())
                                };
                                let (wkt, srid, _) = extract_geometry_from_value(&probe);
                                ta.update(cx, |st, cx| st.set_value(wkt, window, cx));
                                if let Some(id) = srid {
                                    set_input_val(&ed.geom_srid, id.to_string(), window, cx);
                                }
                            }
                            FieldEditorMode::Text => {
                                let s = String::from_utf8_lossy(&ed.raw_bytes).into_owned();
                                ta.update(cx, |st, cx| st.set_value(s, window, cx));
                            }
                        }
                    }
                    Err(e) => {
                        ed.error = Some(tf(Msg::ReadFileFailed, &[("error", &e.to_string())]));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn export_field_editor_bytes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.sync_hex_buffer_from_textarea(cx) {
            if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                ed.error = Some(err);
            }
            cx.notify();
            return;
        }
        let (bytes, suggested_name) = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => {
                let ext = detect_image_info(&ed.raw_bytes)
                    .map(|i| i.format.extension())
                    .unwrap_or("bin");
                let stem = crate::gui::runtime::sanitize_export_stem(&ed.column_name);
                (ed.raw_bytes.clone(), format!("{stem}.{ext}"))
            }
            _ => return,
        };
        let dir = self
            .last_export_dir
            .clone()
            .filter(|p| p.is_dir())
            .unwrap_or_else(default_export_dir);
        let receiver = cx.prompt_for_new_path(&dir, Some(&suggested_name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(picked))) = receiver.await else {
                return;
            };
            let file_name = picked
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            let byte_len = bytes.len();
            let parent = picked.parent().map(|p| p.to_path_buf());
            let write_res = tokio_rt()
                .spawn(async move { tokio::fs::write(&picked, &bytes).await })
                .await
                .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())));

            this.update_in(cx, |this, _window, cx| {
                if let Some(p) = parent.filter(|p| p.is_dir()) {
                    this.last_export_dir = Some(p);
                }
                if let Some(ModalState::FieldEditor(ed)) = this.modal.as_mut() {
                    match write_res {
                        Ok(()) => {
                            ed.error = None;
                            ed.notice = Some(tf(
                                Msg::FileSavedNotice,
                                &[("size", &format_byte_size(byte_len)), ("name", &file_name)],
                            ));
                        }
                        Err(e) => {
                            ed.error = Some(tf(Msg::WriteFileFailed, &[("error", &e.to_string())]));
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn clear_field_editor_binary(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() else {
            return;
        };
        ed.raw_bytes.clear();
        ed.image_cache = None;
        ed.error = None;
        ed.notice = None;
        let ta = ed.textarea.clone();
        ta.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        cx.notify();
    }

    pub(crate) fn copy_field_editor_hex(&mut self, cx: &mut Context<Self>) {
        let _ = self.sync_hex_buffer_from_textarea(cx);
        if let Some(ModalState::FieldEditor(ed)) = &self.modal {
            let hex_str = hex::encode_upper(&ed.raw_bytes);
            cx.write_to_clipboard(ClipboardItem::new_string(hex_str));
        }
    }

    pub(crate) fn copy_field_editor_base64(&mut self, cx: &mut Context<Self>) {
        let _ = self.sync_hex_buffer_from_textarea(cx);
        if let Some(ModalState::FieldEditor(ed)) = &self.modal {
            let b64 = encode_base64(&ed.raw_bytes);
            cx.write_to_clipboard(ClipboardItem::new_string(b64));
        }
    }

    pub(crate) fn set_field_editor_geom_format(
        &mut self,
        target: GeometryEditFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (current, ta) = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => (ed.geom_format, ed.textarea.clone()),
            _ => return,
        };
        if current == target {
            return;
        }
        let raw = ta.read(cx).value().to_string();
        let converted = match (current, target) {
            (GeometryEditFormat::Wkt, GeometryEditFormat::GeoJson) => {
                if raw.trim().is_empty() {
                    Ok(String::new())
                } else {
                    parse_geometry_text(&raw).and_then(|(_, g)| {
                        serde_json::to_string_pretty(&geometry_to_geojson(&g))
                            .map_err(|e| e.to_string())
                    })
                }
            }
            (GeometryEditFormat::GeoJson, GeometryEditFormat::Wkt) => {
                if raw.trim().is_empty() {
                    Ok(String::new())
                } else {
                    geojson_to_geometry(&raw).map(|g| geometry_to_wkt(&g))
                }
            }
            _ => Ok(raw),
        };
        match converted {
            Ok(text) => {
                ta.update(cx, |s, cx| s.set_value(text, window, cx));
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.geom_format = target;
                    ed.error = None;
                }
            }
            Err(e) => {
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = Some(tf(Msg::GeometryInvalidStatus, &[("error", &e)]));
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn apply_field_editor_geom_template(
        &mut self,
        wkt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() else {
            return;
        };
        ed.is_null = false;
        ed.error = None;
        let ta = ed.textarea.clone();
        let text = match ed.geom_format {
            GeometryEditFormat::Wkt => wkt.to_string(),
            GeometryEditFormat::GeoJson => parse_geometry_text(wkt)
                .ok()
                .and_then(|(_, g)| serde_json::to_string_pretty(&geometry_to_geojson(&g)).ok())
                .unwrap_or_else(|| wkt.to_string()),
        };
        ta.update(cx, |s, cx| s.set_value(text, window, cx));
        cx.notify();
    }

    pub(crate) fn set_field_editor_geom_srid(
        &mut self,
        srid: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inp = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => ed.geom_srid.clone(),
            _ => return,
        };
        set_input_val(&inp, srid, window, cx);
        cx.notify();
    }

    pub(crate) fn commit_field_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // First validate & compute the CellWriteValue without discarding the modal on error.
        if let Err(err) = self.sync_hex_buffer_from_textarea(cx) {
            if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                ed.error = Some(err);
            }
            cx.notify();
            return;
        }

        let write_val_res: Result<CellWriteValue, String> = match &self.modal {
            Some(ModalState::FieldEditor(ed)) => {
                if ed.is_null {
                    Ok(CellWriteValue::Null)
                } else {
                    match ed.mode {
                        FieldEditorMode::Text => Ok(CellWriteValue::Scalar {
                            raw: ed.textarea.read(cx).value().to_string(),
                            column_type: ed.column_type.clone(),
                        }),
                        FieldEditorMode::Json => {
                            let raw = ed.textarea.read(cx).value().to_string();
                            let inspection = inspect_json(&raw);
                            if !inspection.valid {
                                Err(tf(
                                    Msg::JsonInvalidStatus,
                                    &[("error", inspection.error.as_deref().unwrap_or("invalid"))],
                                ))
                            } else {
                                Ok(CellWriteValue::Json {
                                    text: raw.trim().to_string(),
                                    column_type: ed.column_type.clone(),
                                })
                            }
                        }
                        FieldEditorMode::Hex => Ok(CellWriteValue::Bytes(ed.raw_bytes.clone())),
                        FieldEditorMode::Image => Ok(image_bytes_to_write_value(
                            &ed.raw_bytes,
                            ed.image_storage,
                            ed.column_type.clone(),
                        )),
                        FieldEditorMode::Geometry => {
                            let raw = ed.textarea.read(cx).value().to_string();
                            let srid_str = read_input_val(&ed.geom_srid, cx);
                            let srid_from_input = if srid_str.trim().is_empty() {
                                None
                            } else {
                                match srid_str.trim().parse::<u32>() {
                                    Ok(n) => Some(n),
                                    Err(_) => {
                                        return {
                                            if let Some(ModalState::FieldEditor(ed_mut)) =
                                                self.modal.as_mut()
                                            {
                                                ed_mut.error = Some(tf(
                                                    Msg::GeometryInvalidStatus,
                                                    &[("error", "Invalid SRID")],
                                                ));
                                            }
                                            cx.notify();
                                        };
                                    }
                                }
                            };
                            match ed.geom_format {
                                GeometryEditFormat::Wkt => match parse_geometry_text(&raw) {
                                    Ok((parsed_srid, _)) => {
                                        let wkt_body = raw
                                            .trim()
                                            .split_once(';')
                                            .filter(|(p, _)| {
                                                p.trim().to_ascii_uppercase().starts_with("SRID=")
                                            })
                                            .map(|(_, rest)| rest.trim().to_string())
                                            .unwrap_or_else(|| raw.trim().to_string());
                                        Ok(CellWriteValue::Geometry {
                                            wkt: wkt_body,
                                            srid: srid_from_input.or(parsed_srid),
                                            column_type: ed.column_type.clone(),
                                        })
                                    }
                                    Err(e) => Err(tf(Msg::GeometryInvalidStatus, &[("error", &e)])),
                                },
                                GeometryEditFormat::GeoJson => match geojson_to_geometry(&raw) {
                                    Ok(g) => Ok(CellWriteValue::Geometry {
                                        wkt: geometry_to_wkt(&g),
                                        srid: srid_from_input,
                                        column_type: ed.column_type.clone(),
                                    }),
                                    Err(e) => Err(tf(Msg::GeometryInvalidStatus, &[("error", &e)])),
                                },
                            }
                        }
                    }
                }
            }
            _ => return,
        };

        let write_val = match write_val_res {
            Ok(v) => v,
            Err(err) => {
                if let Some(ModalState::FieldEditor(ed)) = self.modal.as_mut() {
                    ed.error = Some(err);
                }
                cx.notify();
                return;
            }
        };

        let Some(ModalState::FieldEditor(mut editor)) = self.modal.take() else {
            return;
        };
        self._modal_subscriptions.clear();

        // If opened from RowEditor, apply back to that column and return to RowEditor.
        if let Some(mut parent_row) = editor.return_to_row.take() {
            let col_idx = editor.col;
            if let Some(field) = parent_row
                .fields
                .iter_mut()
                .find(|f| f.col_index == col_idx)
            {
                match &write_val {
                    CellWriteValue::Null => {
                        field.is_null = true;
                        field.rich_value = Some(CellWriteValue::Null);
                        field.modified = true;
                    }
                    CellWriteValue::Scalar { raw, .. } if !raw.contains('\n') => {
                        field.is_null = false;
                        field.rich_value = None;
                        set_input_val(&field.input, raw.clone(), window, cx);
                        field.modified = true;
                    }
                    other => {
                        field.is_null = false;
                        field.rich_value = Some(other.clone());
                        field.modified = true;
                    }
                }
                field.editor_mode = editor.mode;
            }
            parent_row.error = None;
            self.bind_row_editor_subscriptions(&parent_row, window, cx);
            self.modal = Some(ModalState::EditRow(parent_row));
            cx.notify();
            return;
        }

        self.update_cell_typed(editor.row, editor.col, write_val, window, cx);
    }
}
