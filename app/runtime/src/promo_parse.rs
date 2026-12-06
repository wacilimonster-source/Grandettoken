//! AI 优惠列表解析：JSON-LD `ItemList` 与 HTML 卡片摘要（不引入 HTML 解析依赖）。

use serde_json::Value;

const PROMO_HOST: &str = "www.aipromonow.com";
const PROMO_PATH: &str = "/promos/";

#[derive(Debug, Clone, serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromoItem {
    pub title: String,
    pub summary: String,
    pub url: String,
}

pub(crate) fn page_count(html: &str) -> usize {
    let lower = html.to_ascii_lowercase();
    let mut max = 1;
    for (prefix, quote) in [
        ("href=\"/deals?page=", b'"'),
        ("href='/deals?page=", b'\''),
    ] {
        let mut cursor = 0;
        while let Some(found) = lower[cursor..].find(prefix) {
            let start = cursor + found + prefix.len();
            let rest = &lower[start..];
            let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 && rest.as_bytes().get(digits).copied() == Some(quote) {
                if let Ok(page) = rest[..digits].parse::<usize>() {
                    max = max.max(page);
                }
            }
            cursor = start;
        }
    }
    max
}

pub(crate) fn parse_promo_page(html: &str, page_url: &str) -> Result<Vec<PromoItem>, String> {
    let lower = html.to_ascii_lowercase();
    let mut values = Vec::new();
    for body in ld_json_bodies(html, &lower) {
        let Ok(value) = serde_json::from_str::<Value>(body) else {
            return Err("优惠列表格式异常".into());
        };
        values.push(value);
    }
    let mut lists = Vec::new();
    for value in &values {
        collect_item_lists(value, &mut lists);
    }
    let lists: Vec<&Value> = lists
        .into_iter()
        .filter(|list| list.get("url").and_then(Value::as_str) == Some(page_url))
        .collect();
    if lists.is_empty() {
        return Err("优惠页面没有结构化条目".into());
    }
    if lists.len() != 1 {
        return Err("优惠列表格式异常".into());
    }
    let Some(entries) = lists[0].get("itemListElement").and_then(Value::as_array) else {
        return Err("优惠列表格式异常".into());
    };
    let count = lists[0].get("numberOfItems").and_then(Value::as_u64);
    if entries.is_empty() || count != Some(entries.len() as u64) {
        return Err("优惠列表格式异常".into());
    }

    let mut items = Vec::with_capacity(entries.len());
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let item = entry.get("item").filter(|v| v.is_object()).unwrap_or(entry);
        let title = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let raw_url = item.get("url").and_then(Value::as_str).unwrap_or("");
        if title.is_empty() {
            return Err("优惠条目格式异常".into());
        }
        let (url, slug) = validate_promo_url(raw_url)?;
        if !seen.insert(url.clone()) {
            return Err("优惠条目格式异常".into());
        }
        items.push(PromoItem {
            title: title.to_string(),
            summary: card_summary(html, &lower, &slug),
            url,
        });
    }
    Ok(items)
}

fn ld_json_bodies<'a>(html: &'a str, lower: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(found) = lower[cursor..].find("<script") {
        let start = cursor + found;
        let Some(gt) = lower[start..].find('>') else {
            break;
        };
        let body_start = start + gt + 1;
        let Some(end) = lower[body_start..].find("</script") else {
            break;
        };
        let body_end = body_start + end;
        if lower[start..start + gt].contains("application/ld+json") {
            out.push(&html[body_start..body_end]);
        }
        cursor = body_end + "</script".len();
    }
    out
}

fn collect_item_lists<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_item_lists(item, out);
            }
        }
        Value::Object(map) => {
            if map.get("@type").and_then(Value::as_str) == Some("ItemList") {
                out.push(value);
            }
            if let Some(graph) = map.get("@graph") {
                collect_item_lists(graph, out);
            }
        }
        _ => {}
    }
}

fn validate_promo_url(raw: &str) -> Result<(String, String), String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| "优惠条目格式异常")?;
    if url.scheme() != "https"
        || url.host_str() != Some(PROMO_HOST)
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("优惠条目格式异常".into());
    }
    let path = percent_decode(url.path()).ok_or("优惠条目格式异常")?;
    let slug = path
        .strip_prefix(PROMO_PATH)
        .filter(|slug| !slug.is_empty() && slug.chars().all(|c| c.is_alphanumeric() || c == '-'))
        .ok_or("优惠条目格式异常")?;
    Ok((url.as_str().to_string(), slug.to_string()))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_value(bytes.get(i + 1).copied()?)?;
            let lo = hex_value(bytes.get(i + 2).copied()?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn card_summary(html: &str, lower: &str, slug: &str) -> String {
    let Some((id_pos, id_len)) = find_promo_id(html, slug) else {
        return String::new();
    };
    let card_end = element_end(html, lower, id_pos);
    let segment = &html[id_pos + id_len..card_end];
    let segment_lower = &lower[id_pos + id_len..card_end];
    let Some(body_start) = find_p_tag(segment_lower) else {
        return String::new();
    };
    let body = &segment[body_start..];
    let body_lower = &segment_lower[body_start..];
    let Some(close) = find_close_p(body_lower) else {
        return String::new();
    };
    text_content(&body[..close])
}

fn find_promo_id(html: &str, slug: &str) -> Option<(usize, usize)> {
    let double = format!("id=\"promo-{slug}\"");
    let single = format!("id='promo-{slug}'");
    [double, single]
        .iter()
        .filter_map(|needle| html.find(needle).map(|pos| (pos, needle.len())))
        .min_by_key(|(pos, _)| *pos)
}

/// 从带 `id` 的开始标签向后找到同名的结束标签，避免把卡片外的 `<p>` 当摘要。
fn element_end(html: &str, lower: &str, id_pos: usize) -> usize {
    let fallback = html.len();
    let Some(open) = lower[..id_pos].rfind('<') else {
        return fallback;
    };
    if lower[open..id_pos].contains('>') {
        return fallback;
    }
    let name: String = lower[open + 1..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if name.is_empty() {
        return fallback;
    }
    let Some(gt) = lower[open..].find('>') else {
        return fallback;
    };
    let mut cursor = open + gt + 1;
    if lower[open..cursor].trim_end_matches('>').ends_with('/') {
        return cursor;
    }
    let mut depth = 1usize;
    while let Some(found) = lower[cursor..].find('<') {
        let at = cursor + found;
        let after = &lower[at..];
        let closing = after.starts_with("</");
        let rest = if closing { &after[2..] } else { &after[1..] };
        if tag_matches(rest, &name) {
            let Some(end) = lower[at..].find('>') else {
                return fallback;
            };
            cursor = at + end + 1;
            if closing {
                depth -= 1;
                if depth == 0 {
                    return cursor;
                }
            } else if !lower[at..at + end].trim_end().ends_with('/') {
                depth += 1;
            }
        } else {
            cursor = at + 1;
        }
    }
    fallback
}

fn tag_matches(rest: &str, name: &str) -> bool {
    if !rest.starts_with(name) {
        return false;
    }
    rest.as_bytes()
        .get(name.len())
        .copied()
        .is_none_or(is_tag_boundary)
}

fn is_tag_boundary(byte: u8) -> bool {
    matches!(byte, b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/')
}

fn find_p_tag(lower: &str) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut cursor = 0;
    while let Some(found) = lower[cursor..].find("<p") {
        let at = cursor + found;
        if bytes.get(at + 2).copied().is_some_and(is_tag_boundary) {
            return lower[at..].find('>').map(|gt| at + gt + 1);
        }
        cursor = at + 2;
    }
    None
}

fn find_close_p(lower: &str) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut cursor = 0;
    while let Some(found) = lower[cursor..].find("</p") {
        let at = cursor + found;
        if bytes.get(at + 3).copied().is_some_and(is_tag_boundary) {
            return Some(at);
        }
        cursor = at + 3;
    }
    None
}

fn text_content(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut rest = fragment;
    while let Some(lt) = rest.find('<') {
        decode_entities_into(&rest[..lt], &mut out);
        let after = &rest[lt..];
        if let Some(comment) = after.strip_prefix("<!--") {
            if let Some(end) = comment.find("-->") {
                rest = &comment[end + 3..];
                continue;
            }
        }
        if let Some(gt) = after.find('>') {
            rest = &after[gt + 1..];
        } else {
            rest = "";
        }
    }
    decode_entities_into(rest, &mut out);
    out.trim().to_string()
}

fn decode_entities_into(input: &str, out: &mut String) {
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';') else {
            out.push_str(tail);
            return;
        };
        let entity = &tail[1..semi];
        match decode_entity(entity) {
            Some(ch) => out.push(ch),
            None => out.push_str(&tail[..=semi]),
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        "nbsp" => return Some('\u{a0}'),
        _ => {}
    }
    let number = entity.strip_prefix('#')?;
    let (radix, digits) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (16, hex),
        None => (10, number),
    };
    u32::from_str_radix(digits, radix)
        .ok()
        .and_then(char::from_u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://www.aipromonow.com/deals";

    fn pct(slug: &str) -> String {
        slug.bytes()
            .map(|b| match b {
                b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'-' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }

    fn list_html(page_url: &str, items: &[(&str, &str)], number: usize) -> String {
        let entries: Vec<Value> = items
            .iter()
            .map(|(name, url)| serde_json::json!({ "name": name, "url": url }))
            .collect();
        let list = serde_json::json!([{
            "@type": "ItemList",
            "url": page_url,
            "numberOfItems": number,
            "itemListElement": entries,
        }]);
        format!(r#"<script type="application/ld+json">{list}</script>"#)
    }

    #[test]
    fn chinese_percent_encoded_slug_and_card_summary_are_parsed() {
        let slug = "0-元-开通试用-gemini-ultra-x20";
        let url = format!("https://www.aipromonow.com/promos/{}", pct(slug));
        let mut html = list_html(PAGE, &[("0 元 开通试用 Gemini Ultra X20", &url)], 1);
        html.push_str(&format!(
            r#"<div class="card" id="promo-{slug}"><svg><polyline points="12 6"/></svg><p class="summary">中文摘要 &amp; 条件</p></div>"#
        ));
        let items = parse_promo_page(&html, PAGE).expect("valid chinese page");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "0 元 开通试用 Gemini Ultra X20");
        assert_eq!(items[0].summary, "中文摘要 & 条件");
        assert_eq!(items[0].url, url);
        assert!(items[0].url.contains("%E5%85%83"));
    }

    #[test]
    fn unsafe_and_malformed_entry_urls_are_rejected() {
        let bad = [
            "https://www.aipromonow.com/promos/%E4%B8".to_string(),
            "https://www.aipromonow.com/promos/%ZZ".to_string(),
            "https://www.aipromonow.com/promos/%2e%2e%2fevil".to_string(),
            "https://www.aipromonow.com/promos/../evil".to_string(),
            "https://www.aipromonow.com/promos/a%2Fb".to_string(),
            "https://evil.example/promos/deal".to_string(),
            "http://www.aipromonow.com/promos/deal".to_string(),
            "https://www.aipromonow.com:8443/promos/deal".to_string(),
            "https://user:pass@www.aipromonow.com/promos/deal".to_string(),
            format!("{PAGE}/promos/deal?ref=1"),
            format!("{PAGE}/promos/deal#frag"),
        ];
        for url in bad {
            let html = list_html(PAGE, &[("坏条目", &url)], 1);
            assert!(
                parse_promo_page(&html, PAGE).is_err(),
                "should reject {url}"
            );
        }
    }
}
