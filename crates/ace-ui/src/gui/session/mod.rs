//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

mod build;
mod catalog;
mod connect;
mod sidebar;
mod structure_apply;

pub(crate) use structure_apply::apply_structure_to_session;
