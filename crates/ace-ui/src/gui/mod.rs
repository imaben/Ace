//! GPUI Kit desktop shell — faithful minimalist Sequel Ace layout & workflows.

pub mod connection_view;
pub mod console;
pub mod data_grid;
mod ddl_form;
pub mod design;
pub mod loading;
pub mod modals;
pub mod root;
pub mod runtime;
mod sa_theme;
pub mod shortcuts;
pub mod sql_complete;
pub mod sql_highlight;
pub mod state;
pub mod theme;
mod widgets;
mod window_tabs;
pub mod workspace_view;

pub use root::run_gui;
