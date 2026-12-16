//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

mod delete;
mod field_editor;
mod grid;
mod paging;
mod row_modal;

pub(crate) use paging::{content_row_range, has_next_content_page};
