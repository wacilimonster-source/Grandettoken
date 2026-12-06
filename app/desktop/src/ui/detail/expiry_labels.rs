//! 积分包中文标签（从 `expiry.rs` 拆出）。
use super::expiry::{SOURCE_ZH, STRUCT_WORDS, WORD_ZH};

pub fn pack_label_zh(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return "积分包".into();
    }
    if s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return s.to_string();
    }
    let lower = s.to_ascii_lowercase();
    let phrase = match lower.as_str() {
        "purchased credits" => Some("购买积分包"),
        "bonus credits" | "bonus" => Some("赠送积分包"),
        "trial credits" => Some("试用积分包"),
        "free credits" => Some("免费积分包"),
        "add-on credits" => Some("加量包"),
        "gift credits" => Some("活动赠送积分包"),
        _ => None,
    };
    if let Some(p) = phrase {
        return p.into();
    }
    let upper = s.to_ascii_uppercase();
    // campaignKey：ACT-YYYYMMDD-N
    if let Some(rest) = upper.strip_prefix("ACT-") {
        if let Some(date) = rest.get(..8) {
            if date.bytes().all(|b| b.is_ascii_digit()) {
                return format!("活动积分包 · {}-{}-{}", &date[0..4], &date[4..6], &date[6..8]);
            }
        }
    }
    let key = upper
        .strip_prefix("RESOURCE_PACKAGE_SOURCE_")
        .unwrap_or(&upper);
    if let Some((_, zh)) = SOURCE_ZH.iter().find(|(k, _)| *k == key) {
        return (*zh).into();
    }
    if upper
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' ')
    {
        let words: Vec<&str> = upper
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let semantic: Vec<&str> = words
            .into_iter()
            .filter(|w| !STRUCT_WORDS.contains(w))
            .collect();
        let mut zh: Vec<&str> = Vec::new();
        let mut ok = !semantic.is_empty();
        for w in &semantic {
            match WORD_ZH.iter().find(|(k, _)| k == w) {
                Some((_, v)) => {
                    if !zh.contains(v) {
                        zh.push(v);
                    }
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            return format!("{}积分包", zh.join(""));
        }
    }
    format!("积分包 · {s}")
}

#[cfg(test)]
mod tests {
    use super::pack_label_zh;

    #[test]
    fn act_prefix_with_multibyte_chars_does_not_panic() {
        assert_eq!(pack_label_zh("ACT-20261206-1"), "活动积分包 · 2026-12-06");
        assert_eq!(pack_label_zh("ACT-あああ"), "积分包 · ACT-あああ");
        assert_eq!(pack_label_zh("ACT-가나다라"), "积分包 · ACT-가나다라");
        assert_eq!(pack_label_zh("ACT-ＡＢＣＤ"), "积分包 · ACT-ＡＢＣＤ");
    }
}
