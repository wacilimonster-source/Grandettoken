//! AI 优惠页面拉取（无 Tauri 依赖，仅允许官方域名）。

use std::time::Duration;

use crate::AppRuntime;

const PROMO_ORIGIN: &str = "https://www.aipromonow.com";
const PROMO_PAGE_LIMIT: usize = 3;
const MAX_PROMO_BYTES: usize = 2_000_000;

pub use crate::promo_parse::PromoItem;

/// 优惠列表每半小时刷新，复用连接池并把客户端初始化错误交给界面。
fn promo_client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Grandettoken/0.4 (+https://github.com/wacil/Grandettoken)")
        .redirect(reqwest::redirect::Policy::none())
}

fn promo_client() -> Result<&'static reqwest::Client, String> {
    static PROMO_HTTP: std::sync::OnceLock<Result<reqwest::Client, String>> =
        std::sync::OnceLock::new();
    PROMO_HTTP
        .get_or_init(|| {
            promo_client_builder()
                .build()
                .map_err(|_| "优惠网络客户端初始化失败".into())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn promo_page_url(origin: &str, page: usize) -> String {
    if page <= 1 {
        format!("{origin}/deals")
    } else {
        format!("{origin}/deals?page={page}")
    }
}

async fn fetch_html(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let mut response = match client.get(url).send().await {
        Ok(resp) => resp,
        Err(first_err) => {
            // 冷启动或代理刚就绪时偶发连接抖动，短暂退避后自动重试一次。
            tokio::time::sleep(Duration::from_millis(1200)).await;
            match client.get(url).send().await {
                Ok(resp) => resp,
                Err(e) => {
                    let detail = format!("first={first_err}; retry={e}");
                    tokenscope_core::diaglog::write_keyed("promo", "fetch", &detail);
                    return Err(if e.is_timeout() {
                        "连接优惠来源超时".to_string()
                    } else {
                        "无法连接优惠来源".to_string()
                    });
                }
            }
        }
    };
    if !response.status().is_success() {
        return Err(format!("优惠来源返回 HTTP {}", response.status().as_u16()));
    }
    if response.content_length().unwrap_or(0) > MAX_PROMO_BYTES as u64 {
        return Err("优惠页面内容过大".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "读取优惠页面失败".to_string())?
    {
        if chunk.len() > MAX_PROMO_BYTES.saturating_sub(bytes.len()) {
            return Err("优惠页面内容过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| "优惠页面编码无效".into())
}

impl AppRuntime {
    pub async fn fetch_promo_page(&self, page: u32) -> Result<String, String> {
        if !(1..=100).contains(&page) {
            return Err("优惠页码超出范围".into());
        }
        fetch_html(promo_client()?, &promo_page_url(PROMO_ORIGIN, page as usize)).await
    }

    /// 官网最多 3 页；任一页请求或解析失败都整体报错，由调用方保留上次快照。
    pub async fn fetch_promo_items(&self) -> Result<Vec<PromoItem>, String> {
        load_promo_items(promo_client()?).await
    }
}

async fn load_promo_items(client: &reqwest::Client) -> Result<Vec<PromoItem>, String> {
    load_promo_items_from(client, PROMO_ORIGIN).await
}

async fn load_promo_items_from(
    client: &reqwest::Client,
    origin: &str,
) -> Result<Vec<PromoItem>, String> {
    let first_url = promo_page_url(origin, 1);
    let first_html = fetch_html(client, &first_url).await?;
    let pages = crate::promo_parse::page_count(&first_html).min(PROMO_PAGE_LIMIT);
    let mut items = crate::promo_parse::parse_promo_page(&first_html, &first_url)?;
    for page in 2..=pages {
        let url = promo_page_url(origin, page);
        let html = fetch_html(client, &url).await?;
        items.extend(crate::promo_parse::parse_promo_page(&html, &url)?);
    }
    let mut seen = std::collections::HashSet::new();
    items.retain(|item| seen.insert(item.url.clone()));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    fn test_client() -> reqwest::Client {
        promo_client_builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("test client")
    }

    /// 每次连接只回一份固定响应；`Connection: close` 保证请求不会复用连接。
    fn serve_with(build: impl FnOnce(&str) -> Vec<Vec<u8>>) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test server");
        let addr = listener.local_addr().expect("test server addr");
        let base = format!("http://{addr}");
        let responses = build(&base);
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(&response);
            }
        });
        base
    }

    fn serve(responses: Vec<Vec<u8>>) -> String {
        serve_with(|_| responses)
    }

    fn response(status: &str, body: &[u8], headers: &str) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn streamed_response(body: &[u8]) -> Vec<u8> {
        let mut out =
            b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n"
                .to_vec();
        out.extend_from_slice(body);
        out
    }

    const PAGE: &str = "https://www.aipromonow.com/deals";

    fn list_html(page_url: &str, items: &[(&str, &str)], number: usize) -> String {
        let entries: Vec<serde_json::Value> = items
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

    fn page_html(page_url: &str, items: &[(&str, &str)], page_links: &[usize]) -> String {
        let nav: String = page_links
            .iter()
            .map(|page| format!(r#"<a href="/deals?page={page}">{page}</a>"#))
            .collect();
        format!("{}{nav}", list_html(page_url, items, items.len()))
    }

    #[tokio::test]
    async fn oversized_promo_page_is_rejected() {
        let body = vec![b'a'; MAX_PROMO_BYTES + 1];
        let base = serve(vec![streamed_response(&body)]);
        let err = fetch_html(&test_client(), &format!("{base}/deals"))
            .await
            .expect_err("oversized body must fail");
        assert!(err.contains("内容过大"), "{err}");
    }

    #[tokio::test]
    async fn oversized_content_length_is_rejected_before_body() {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2000001\r\nConnection: close\r\n\r\n";
        let base = serve(vec![head.as_bytes().to_vec()]);
        let err = fetch_html(&test_client(), &format!("{base}/deals"))
            .await
            .expect_err("oversized length must fail");
        assert!(err.contains("内容过大"), "{err}");
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let base = serve(vec![response(
            "302 Found",
            b"",
            "Location: https://www.aipromonow.com/deals\r\n",
        )]);
        let err = fetch_html(&test_client(), &format!("{base}/deals"))
            .await
            .expect_err("redirect must not be followed");
        assert!(err.contains("HTTP 302"), "{err}");
    }

    #[tokio::test]
    async fn any_page_failure_aborts_the_whole_list() {
        let base = serve_with(|base| {
            vec![
                response(
                    "200 OK",
                    page_html(
                        &format!("{base}/deals"),
                        &[(
                            "新优惠",
                            "https://www.aipromonow.com/promos/new-deal",
                        )],
                        &[2, 3],
                    )
                    .as_bytes(),
                    "",
                ),
                response("500 Internal Server Error", b"boom", ""),
            ]
        });
        let err = load_promo_items_from(&test_client(), &base)
            .await
            .expect_err("second page failure must abort");
        assert!(err.contains("HTTP 500"), "{err}");
    }

    #[tokio::test]
    async fn broken_later_page_aborts_the_whole_list() {
        let base = serve_with(|base| {
            vec![
                response(
                    "200 OK",
                    page_html(
                        &format!("{base}/deals"),
                        &[(
                            "新优惠",
                            "https://www.aipromonow.com/promos/new-deal",
                        )],
                        &[2, 3],
                    )
                    .as_bytes(),
                    "",
                ),
                response("200 OK", b"<html><body>not a promo page</body></html>", ""),
            ]
        });
        let err = load_promo_items_from(&test_client(), &base)
            .await
            .expect_err("broken second page must abort");
        assert!(err.contains("结构化条目"), "{err}");
    }

    #[tokio::test]
    async fn single_page_site_is_not_queried_beyond_the_first_page() {
        let base = serve_with(|base| {
            vec![response(
                "200 OK",
                page_html(
                    &format!("{base}/deals"),
                    &[(
                        "新优惠",
                        "https://www.aipromonow.com/promos/new-deal",
                    )],
                    &[],
                )
                .as_bytes(),
                "",
            )]
        });
        let items = load_promo_items_from(&test_client(), &base)
            .await
            .expect("single page");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://www.aipromonow.com/promos/new-deal");
    }

    #[test]
    fn graph_wrapped_item_list_is_accepted() {
        let url = "https://www.aipromonow.com/promos/graph-deal";
        let html = format!(
            r#"<script type="application/ld+json">{{"@graph":[{{"@type":"ItemList","url":"{PAGE}","numberOfItems":1,"itemListElement":[{{"name":"图条目","url":"{url}"}}]}}]}}</script>"#
        );
        let items = crate::promo_parse::parse_promo_page(&html, PAGE).expect("graph list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, url);
    }

    #[test]
    fn broken_list_structure_is_rejected() {
        let url = "https://www.aipromonow.com/promos/deal";
        let parse = crate::promo_parse::parse_promo_page;
        assert!(parse(&list_html(PAGE, &[("条目", url)], 2), PAGE).is_err());

        let duplicate = list_html(PAGE, &[("一", url), ("二", url)], 2);
        assert!(parse(&duplicate, PAGE).is_err());
        assert!(parse(&list_html(PAGE, &[], 0), PAGE).is_err());

        let wrong_page = list_html("https://www.aipromonow.com/deals?page=2", &[("条目", url)], 1);
        assert!(parse(&wrong_page, PAGE).is_err());

        let invalid_json = r#"<script type="application/ld+json">{oops</script>"#;
        assert!(parse(invalid_json, PAGE).is_err());

        let multiple =
            list_html(PAGE, &[("条目", url)], 1) + &list_html(PAGE, &[("条目二", url)], 1);
        assert!(parse(&multiple, PAGE).is_err());
    }

    #[test]
    fn card_without_paragraph_does_not_borrow_outside_text() {
        let url = "https://www.aipromonow.com/promos/no-summary";
        let html = list_html(PAGE, &[("无摘要", url)], 1)
            + r#"<div id="promo-no-summary"></div><p>卡片外的页脚</p>"#;
        let items = crate::promo_parse::parse_promo_page(&html, PAGE).expect("card without p");
        assert_eq!(items[0].summary, "");
    }

    #[test]
    fn pagination_count_uses_only_exact_page_links() {
        let html = r#"<a href="/deals?page=2">2</a><a href='/deals?page=19'>19</a><a href="/deals?page=2abc">bad</a>"#;
        assert_eq!(crate::promo_parse::page_count(html), 19);
        assert_eq!(crate::promo_parse::page_count("<p>没有分页</p>"), 1);
    }

    #[tokio::test]
    async fn multi_page_results_keep_order_and_drop_cross_page_duplicates() {
        let (a, b, c, d) = (
            "https://www.aipromonow.com/promos/a",
            "https://www.aipromonow.com/promos/b",
            "https://www.aipromonow.com/promos/c",
            "https://www.aipromonow.com/promos/d",
        );
        let base = serve_with(|base| {
            vec![
                response(
                    "200 OK",
                    page_html(
                        &format!("{base}/deals"),
                        &[("一", a), ("二", b)],
                        &[2, 3, 4],
                    )
                    .as_bytes(),
                    "",
                ),
                response(
                    "200 OK",
                    page_html(
                        &format!("{base}/deals?page=2"),
                        &[("二", b), ("三", c)],
                        &[],
                    )
                    .as_bytes(),
                    "",
                ),
                response(
                    "200 OK",
                    page_html(&format!("{base}/deals?page=3"), &[("四", d)], &[]).as_bytes(),
                    "",
                ),
            ]
        });
        let items = load_promo_items_from(&test_client(), &base)
            .await
            .expect("three pages");
        let urls: Vec<&str> = items.iter().map(|item| item.url.as_str()).collect();
        assert_eq!(urls, [a, b, c, d]);
    }
}
