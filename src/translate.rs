//! Translate the text in the box (Ctrl+Shift+T): Lasso reads the text like Copy text does and opens it in Google
//! Translate in the browser. Nothing is sent anywhere until you press it; no language files on the PC.

/// Google Translate's page with the text filled in: source language guessed, into `to` ("en", "da", ...)
pub fn url(text: &str, to: &str) -> String {
    // Google takes about 5,000 characters in the box; longer text is cut at a word
    let mut t: String = text.trim().chars().take(5000).collect();
    if text.trim().chars().count() > 5000 {
        if let Some(i) = t.rfind(char::is_whitespace) {
            t.truncate(i);
        }
    }
    format!("https://translate.google.com/?sl=auto&tl={}&text={}&op=translate", enc(to), enc(&t))
}

/// The language to translate into: the system's language ("da_DK.UTF-8" -> "da"), English when it can't tell
pub fn system_lang() -> String {
    #[cfg(windows)]
    {
        if let Some(l) = windows_lang() {
            return l;
        }
    }
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(k) {
            if let Some(l) = lang_of(&v) {
                return l;
            }
        }
    }
    "en".into()
}

/// "da_DK.UTF-8" -> "da", "pt_BR" -> "pt", "zh_TW" -> "zh-TW", "C" / "POSIX" -> none
pub fn lang_of(locale: &str) -> Option<String> {
    let base = locale.split(['.', '@']).next().unwrap_or("").replace('-', "_");
    let mut parts = base.split('_');
    let l = parts.next().unwrap_or("").to_lowercase();
    if l.len() < 2 || l.len() > 3 || !l.chars().all(|c| c.is_ascii_alphabetic()) || l == "c" {
        return None;
    }
    // Chinese needs the script, the rest only the language
    if l == "zh" {
        let region = parts.next().unwrap_or("").to_uppercase();
        return Some(if matches!(region.as_str(), "TW" | "HK" | "MO") { "zh-TW".into() } else { "zh-CN".into() });
    }
    Some(l)
}

#[cfg(windows)]
fn windows_lang() -> Option<String> {
    // Windows' display language ("da-DK"): PowerShell's culture is slow to start, so I read the registry value
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Control Panel\International", "/v", "LocaleName"])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let v = s.lines().find(|l| l.contains("LocaleName"))?.split_whitespace().last()?.to_string();
    lang_of(&v)
}

/// Percent-encoding for a URL query value (UTF-8, everything but A-Z a-z 0-9 - _ . ~)
fn enc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_has_the_text_and_language() {
        assert_eq!(url("Hej verden & co", "en"), "https://translate.google.com/?sl=auto&tl=en&text=Hej%20verden%20%26%20co&op=translate");
        // new lines and non-English letters survive
        assert!(url("Größe\nzwei", "da").contains("text=Gr%C3%B6%C3%9Fe%0Azwei"));
        // long text is cut at a word, under Google's limit
        let long = "word ".repeat(2000);
        let u = url(&long, "en");
        assert!(u.len() < 5000 * 3 + 200);
        assert!(!u.contains("text=%20") && u.ends_with("word&op=translate"));
    }

    #[test]
    fn languages_from_locales() {
        assert_eq!(lang_of("da_DK.UTF-8").as_deref(), Some("da"));
        assert_eq!(lang_of("pt-BR").as_deref(), Some("pt"));
        assert_eq!(lang_of("zh_TW.UTF-8").as_deref(), Some("zh-TW"));
        assert_eq!(lang_of("zh_CN").as_deref(), Some("zh-CN"));
        assert_eq!(lang_of("de_DE@euro").as_deref(), Some("de"));
        assert_eq!(lang_of("C.UTF-8"), None);
        assert_eq!(lang_of("POSIX"), None);
        assert_eq!(lang_of(""), None);
    }
}
