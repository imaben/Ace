//! Specialized field editors (JSON, BLOB/Hex, Image, Geometry, Text),
//! single/batch row editor modal, and insert-row sheet.

mod field_editor;
mod row_edit;
mod row_insert;

use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use gpui_kit::*;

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
}
