pub mod connection;
pub mod console;
pub mod content;
pub mod preferences;
pub mod query;
pub mod server;
pub mod structure;

pub use connection::*;
pub use console::*;
pub use content::*;
pub use preferences::*;
pub use query::*;
pub use server::*;
pub use structure::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainViewTab {
    #[default]
    Structure,
    Content,
    Relations,
    Triggers,
    TableInfo,
    CustomQuery,
}

impl MainViewTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Structure => "Structure",
            Self::Content => "Content",
            Self::Relations => "Relations",
            Self::Triggers => "Triggers",
            Self::TableInfo => "Table Info",
            Self::CustomQuery => "Query",
        }
    }

    pub fn localized_label(self) -> gpui_kit::SharedString {
        use crate::i18n::{t, Msg};
        t(match self {
            Self::Structure => Msg::TabStructure,
            Self::Content => Msg::TabContent,
            Self::Relations => Msg::TabRelations,
            Self::Triggers => Msg::TabTriggers,
            Self::TableInfo => Msg::TabTableInfo,
            Self::CustomQuery => Msg::TabQuery,
        })
    }

    pub fn stable_id(self) -> &'static str {
        self.label()
    }

    pub fn all() -> &'static [MainViewTab] {
        &[
            Self::Structure,
            Self::Content,
            Self::Relations,
            Self::Triggers,
            Self::TableInfo,
            Self::CustomQuery,
        ]
    }
}
