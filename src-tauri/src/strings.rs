//! The shell's own words (tray, menus, downloads, the first page), from
//! `pages/strings.json`: seven languages, the same as the Electron shell's
//! catalog (`startupStrings.ts`). Arabic is Modern Standard Arabic.

use std::sync::OnceLock;

use serde_json::Value;

const STRINGS: &str = include_str!("../pages/strings.json");

fn all() -> &'static Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED.get_or_init(|| serde_json::from_str(STRINGS).unwrap_or_default())
}

/// The shell language for a tag: "ar-SY" → "ar", "es-419" → "es". Chinese
/// without a script or with a mainland region is Simplified ("zh-Hans");
/// Traditional Chinese and every language the shell lacks get English.
pub fn locale_of(tag: &str) -> Option<&'static str> {
    let wanted = tag.trim().replace('_', "-");
    let lower = wanted.to_ascii_lowercase();
    if lower == "zh"
        || lower == "zh-cn"
        || lower == "zh-sg"
        || lower == "zh-hans"
        || lower.starts_with("zh-hans-")
    {
        return Some("zh-Hans");
    }
    let base = lower.split('-').next().unwrap_or("");
    if base == "zh" {
        return None;
    }
    all()
        .as_object()?
        .keys()
        .find(|k| k.as_str() == base)
        .map(|k| k.as_str())
}

/// The app's language once the page has said it, else the system's, else English
pub fn language(chosen: &str) -> &'static str {
    locale_of(chosen)
        .or_else(|| locale_of(&sys_locale::get_locale().unwrap_or_default()))
        .unwrap_or("en")
}

pub fn text(lang: &str, key: &str) -> String {
    let s = all();
    s.get(lang)
        .and_then(|l| l.get(key))
        .or_else(|| s.get("en").and_then(|l| l.get(key)))
        .and_then(|v| v.as_str())
        .unwrap_or(key)
        .to_string()
}

/// "26.3.3-beta.2" → "26.3.3 Beta 2", as the Electron tray showed it
pub fn display_version(version: &str) -> String {
    let v = version.strip_prefix('v').unwrap_or(version);
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let numeric = core.split('.').count() == 3
        && core
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if !numeric {
        return version.to_string();
    }
    let Some(pre) = pre else {
        return core.to_string();
    };
    let split = pre
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(pre.len());
    let (word, rest) = pre.split_at(split);
    let number = rest.trim_start_matches('.');
    if word.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return version.to_string();
    }
    let word = format!(
        "{}{}",
        word[..1].to_ascii_uppercase(),
        word[1..].to_ascii_lowercase()
    );
    if number.is_empty() {
        format!("{core} {word}")
    } else {
        format!("{core} {word} {number}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_tags_map_to_the_shell_languages() {
        assert_eq!(locale_of("ar-SY"), Some("ar"));
        assert_eq!(locale_of("de_AT"), Some("de"));
        assert_eq!(locale_of("es-419"), Some("es"));
        assert_eq!(locale_of("zh-CN"), Some("zh-Hans"));
        assert_eq!(locale_of("zh"), Some("zh-Hans"));
        assert_eq!(locale_of("zh-TW"), None);
        assert_eq!(locale_of("zh-Hant"), None);
        assert_eq!(locale_of("ja-JP"), None);
        assert_eq!(language("ja"), language(""));
    }

    #[test]
    fn every_language_has_every_word() {
        let s = all().as_object().unwrap();
        let en: Vec<&String> = s["en"].as_object().unwrap().keys().collect();
        for (lang, words) in s {
            for k in &en {
                let w = words.get(k.as_str()).and_then(|v| v.as_str()).unwrap_or("");
                assert!(!w.is_empty(), "{lang} lacks {k}");
            }
        }
        for lang in ["en", "ar", "de"] {
            assert!(s.contains_key(lang));
        }
    }

    #[test]
    fn versions_read_as_the_electron_tray_showed_them() {
        assert_eq!(display_version("26.3.3"), "26.3.3");
        assert_eq!(display_version("v26.3.3-beta.2"), "26.3.3 Beta 2");
        assert_eq!(display_version("26.3.3-rc1"), "26.3.3 Rc 1");
        assert_eq!(display_version("26.3.3-beta"), "26.3.3 Beta");
        assert_eq!(display_version("dev"), "dev");
    }
}
