//! Locale identifiers, system-tag parsing, and settings resolution.

use sys_locale::get_locale;

/// UI languages Ace currently ships.
///
/// Add a new variant here, a column in the message catalog, and a
/// `general.language` id when introducing another language later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Locale {
    English,
    ChineseSimplified,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::English, Locale::ChineseSimplified];

    /// Stable id stored in `settings.toml` (`general.language`) when the user
    /// picks a language explicitly.
    pub fn id(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::ChineseSimplified => "zh-Hans",
        }
    }

    /// Language name in that language (for menus and the switcher).
    pub fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::ChineseSimplified => "简体中文",
        }
    }

    /// Short badge used on the window tab-bar switcher.
    pub fn badge(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::ChineseSimplified => "中",
        }
    }

    /// True when `general.language` means "follow the operating system".
    pub fn is_system_setting(saved: &str) -> bool {
        let trimmed = saved.trim();
        trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("system")
            || trimmed.eq_ignore_ascii_case("auto")
    }

    /// Parse an explicit language id such as `en`, `zh-CN`, or `zh_Hans`.
    ///
    /// Returns `None` for `"system"` / empty / unknown tags so the caller can
    /// apply fallback policy separately.
    pub fn parse_explicit(saved: &str) -> Option<Self> {
        if Self::is_system_setting(saved) {
            return None;
        }
        let tag = normalize_tag(saved);
        if tag.is_empty() {
            return None;
        }
        if is_chinese_tag(&tag) {
            return Some(Self::ChineseSimplified);
        }
        if is_english_tag(&tag) {
            return Some(Self::English);
        }
        None
    }

    /// Map an OS / environment locale tag (e.g. `zh_CN.UTF-8`, `zh-TW`) to a UI
    /// language. Any `zh*` tag currently uses Simplified Chinese.
    pub fn from_system_tag(tag: &str) -> Self {
        let tag = normalize_tag(tag);
        if is_chinese_tag(&tag) {
            Self::ChineseSimplified
        } else {
            Self::English
        }
    }

    /// Resolve the effective UI locale.
    ///
    /// - `system` / `auto` / empty → follow `system_tag`
    /// - a recognized explicit id → that language (even if the OS differs)
    /// - an unrecognized explicit id → English
    pub fn resolve(saved: &str, system_tag: &str) -> Self {
        if Self::is_system_setting(saved) {
            Self::from_system_tag(system_tag)
        } else {
            Self::parse_explicit(saved).unwrap_or(Self::English)
        }
    }
}

/// Best-effort operating-system locale tag (`zh-CN`, `en-US`, …).
pub fn system_locale_tag() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && !is_c_locale(trimmed) {
                return trimmed.to_string();
            }
        }
    }
    get_locale().unwrap_or_default()
}

fn is_c_locale(tag: &str) -> bool {
    let t = tag.trim();
    t.eq_ignore_ascii_case("C")
        || t.eq_ignore_ascii_case("POSIX")
        || t.eq_ignore_ascii_case("C.UTF-8")
        || t.eq_ignore_ascii_case("C.utf8")
}

fn normalize_tag(tag: &str) -> String {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Drop encoding / modifier: "zh_CN.UTF-8@euro" → "zh_CN"
    let base = trimmed.split(['.', '@']).next().unwrap_or(trimmed).trim();
    base.replace('_', "-").to_ascii_lowercase()
}

fn is_chinese_tag(normalized: &str) -> bool {
    normalized == "zh" || normalized.starts_with("zh-") || normalized.starts_with("chinese")
}

fn is_english_tag(normalized: &str) -> bool {
    normalized == "en" || normalized.starts_with("en-") || normalized.starts_with("english")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_setting_follows_os_chinese() {
        for tag in [
            "zh",
            "zh-CN",
            "zh_CN",
            "zh-Hans",
            "zh_Hans.UTF-8",
            "zh-TW",
            "zh_TW.UTF-8",
            "zh-Hant",
            "zh-HK",
            "zh-SG",
            "zh_CN.UTF-8",
        ] {
            assert_eq!(
                Locale::resolve("system", tag),
                Locale::ChineseSimplified,
                "system + {tag}"
            );
            assert_eq!(
                Locale::resolve("", tag),
                Locale::ChineseSimplified,
                "empty + {tag}"
            );
            assert_eq!(
                Locale::resolve("auto", tag),
                Locale::ChineseSimplified,
                "auto + {tag}"
            );
        }
    }

    #[test]
    fn system_setting_follows_os_english() {
        for tag in [
            "en",
            "en-US",
            "en_GB.UTF-8",
            "C",
            "POSIX",
            "C.UTF-8",
            "",
            "fr-FR",
            "ja_JP",
        ] {
            assert_eq!(
                Locale::resolve("system", tag),
                Locale::English,
                "system + {tag:?}"
            );
        }
    }

    #[test]
    fn explicit_setting_overrides_os() {
        assert_eq!(Locale::resolve("en", "zh_CN"), Locale::English);
        assert_eq!(Locale::resolve("en-US", "zh-TW"), Locale::English);
        assert_eq!(
            Locale::resolve("zh-Hans", "en_US"),
            Locale::ChineseSimplified
        );
        assert_eq!(Locale::resolve("zh-CN", "en"), Locale::ChineseSimplified);
        assert_eq!(Locale::resolve("zh_CN", "C"), Locale::ChineseSimplified);
        assert_eq!(Locale::resolve("zh-TW", "en_US"), Locale::ChineseSimplified);
    }

    #[test]
    fn unknown_explicit_language_falls_back_to_english() {
        assert_eq!(Locale::resolve("fr", "zh_CN"), Locale::English);
        assert_eq!(Locale::resolve("ja-JP", "zh"), Locale::English);
        assert_eq!(Locale::resolve("not-a-locale", ""), Locale::English);
    }

    #[test]
    fn parse_explicit_ignores_system_tokens() {
        assert_eq!(Locale::parse_explicit("system"), None);
        assert_eq!(Locale::parse_explicit("AUTO"), None);
        assert_eq!(Locale::parse_explicit("  "), None);
        assert_eq!(
            Locale::parse_explicit("zh-Hans"),
            Some(Locale::ChineseSimplified)
        );
        assert_eq!(Locale::parse_explicit("en"), Some(Locale::English));
    }

    #[test]
    fn stored_ids_roundtrip_as_explicit() {
        for locale in Locale::ALL {
            assert_eq!(Locale::parse_explicit(locale.id()), Some(locale));
            assert_eq!(Locale::resolve(locale.id(), "fr-FR"), locale);
        }
    }
}
