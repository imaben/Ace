use ace_core::AppSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrefPane {
    #[default]
    General,
    Tables,
    Editor,
    Network,
    Notifications,
}

impl PrefPane {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Tables => "Tables",
            Self::Editor => "Editor",
            Self::Network => "Network",
            Self::Notifications => "Notifications",
        }
    }

    pub fn localized_label(self) -> gpui_kit::SharedString {
        use crate::i18n::{t, Msg};
        t(match self {
            Self::General => Msg::PrefGeneral,
            Self::Tables => Msg::PrefTables,
            Self::Editor => Msg::PrefEditor,
            Self::Network => Msg::PrefNetwork,
            Self::Notifications => Msg::PrefNotifications,
        })
    }

    pub fn all() -> &'static [PrefPane] {
        &[
            Self::General,
            Self::Tables,
            Self::Editor,
            Self::Network,
            Self::Notifications,
        ]
    }
}

#[derive(Debug, Clone)]
pub struct PreferencesState {
    pub settings: AppSettings,
    pub active_pane: PrefPane,
    pub dirty: bool,
}

impl Default for PreferencesState {
    fn default() -> Self {
        Self {
            settings: AppSettings::default(),
            active_pane: PrefPane::General,
            dirty: false,
        }
    }
}
