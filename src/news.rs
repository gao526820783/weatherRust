//! RSS / Atom 订阅源与固定源新闻拉取、摘要清洗（纯 Rust）。

use crate::config::AppSettings;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NewsItem {
    pub title: String,
    pub time: String,
    pub summary: String,
    pub link: String,
}

fn rel_time(seconds_ago: u64) -> String {
    if seconds_ago < 60 {
        "刚刚".into()
    } else if seconds_ago < 3600 {
        format!("{} 分钟前", seconds_ago / 60)
    } else if seconds_ago < 86400 {
        format!("{} 小时前", seconds_ago / 3600)
    } else {
        format!("{} 天前", seconds_ago / 86400)
    }
}

fn rel_time_from_utc(dt: chrono::DateTime<chrono::Utc>) -> String {
    let secs = (chrono::Utc::now() - dt).num_seconds().max(0) as u64;
    rel_time(secs)
}

/// 兼容 RSS 的 RFC822/RFC2822 与 Atom 的 RFC3339 时间格式。
fn rel_time_from_str(raw: &str) -> String {
    let parsed = chrono::DateTime::parse_from_rfc2822(raw)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(raw));
    match parsed {
        Ok(dt) => rel_time_from_utc(dt.with_timezone(&chrono::Utc)),
        Err(_) => "最近".into(),
    }
}

pub fn is_valid_feed(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn extract_summary(raw: &str) -> String {
    let mut s = raw.to_string();
    if let Some(start) = s.find("<![CDATA[") {
        if let Some(rest) = s[start..].find("]]>") {
            s = s[start + 9..start + rest].to_string();
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    let mut cleaned = String::new();
    let mut prev_space = false;
    for ch in decoded.chars() {
        if ch.is_whitespace() {
            if !prev_space && !cleaned.is_empty() {
                cleaned.push(' ');
            }
            prev_space = true;
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }
    let cleaned = strip_tail_note(&cleaned);
    if cleaned.chars().count() > 200 {
        format!("{}...", cleaned.chars().take(200).collect::<String>())
    } else {
        cleaned
    }
}

const TAIL_NOTES: &[&str] = &[
    "查看全文", "阅读全文", "阅读更多", "查看详情", "查看原文", "阅读原文", "全文阅读",
    "Read more", "Read More", "READ MORE", "Continue reading", "Continue Reading",
    "Read the full article", "Full article",
];

fn strip_tail_note(s: &str) -> String {
    let mut s = s.trim().to_string();
    loop {
        let mut matched = false;
        for n in TAIL_NOTES {
            if let Some(idx) = s.rfind(n) {
                let after = &s[idx + n.len()..];
                let after_trimmed = after
                    .trim_matches(|c: char| c.is_whitespace() || "。.．>»→:：)）".contains(c))
                    .to_string();
                if after_trimmed.is_empty() {
                    s = s[..idx].trim_end().to_string();
                    matched = true;
                    break;
                }
            }
        }
        if !matched || s.is_empty() {
            break;
        }
    }
    s
}

fn extract_tail_link(raw: &str) -> String {
    let raw = raw.replace("&#34;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let mut pos: Option<usize> = None;
    for k in TAIL_NOTES {
        if let Some(p) = raw.find(*k) {
            pos = Some(pos.map_or(p, |q| q.min(p)));
        }
    }
    let p = match pos {
        Some(p) => p,
        None => return String::new(),
    };
    let head = &raw[..p];
    if let Some(hp) = head.rfind("href=") {
        let rest = &head[hp + 5..];
        let (start, delim) = if rest.starts_with('"') {
            (1, '"')
        } else if rest.starts_with('\'') {
            (1, '\'')
        } else {
            (0, '"')
        };
        if let Some(end) = rest[start..].find(delim) {
            let url = &rest[start..start + end];
            if is_valid_feed(url) {
                return url.to_string();
            }
        }
    }
    String::new()
}

fn collect_feeds(settings: &AppSettings) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut feeds = Vec::new();
    for u in settings
        .rss_feeds
        .iter()
        .chain(settings.fixed_sources.iter().filter(|s| s.on).map(|s| &s.url))
    {
        if is_valid_feed(u) && seen.insert(u.clone()) {
            feeds.push(u.clone());
        }
    }
    feeds
}

struct Cache {
    at: Instant,
    /// 缓存对应的订阅源列表；源变化后缓存自动失效，避免刷新竞态下返回旧配置的结果。
    feeds: Vec<String>,
    items: Vec<NewsItem>,
}

static NEWS_CACHE: OnceLock<Mutex<Option<Cache>>> = OnceLock::new();
const NEWS_CACHE_TTL: Duration = Duration::from_secs(30 * 60);

fn cache() -> &'static Mutex<Option<Cache>> {
    NEWS_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn invalidate_cache() {
    if let Ok(mut c) = cache().lock() {
        *c = None;
    }
}

fn parse_rss(body: &str) -> Option<Vec<NewsItem>> {
    let channel = rss::Channel::read_from(body.as_bytes()).ok()?;
    let mut items = Vec::new();
    for it in channel.items().iter().take(50) {
        let title = it.title().unwrap_or("").trim().to_string();
        if title.is_empty() {
            continue;
        }
        let raw_content = it
            .content()
            .filter(|c| !c.trim().is_empty())
            .or_else(|| it.description())
            .unwrap_or("");
        let summary = extract_summary(raw_content);
        let link = it
            .link()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| extract_tail_link(raw_content));
        let time = it
            .pub_date()
            .map(rel_time_from_str)
            .unwrap_or_else(|| "最近".into());
        items.push(NewsItem { title, time, summary, link });
    }
    Some(items)
}

fn parse_atom(body: &str) -> Option<Vec<NewsItem>> {
    let feed = atom_syndication::Feed::read_from(body.as_bytes()).ok()?;
    let mut items = Vec::new();
    for entry in feed.entries().iter().take(50) {
        let title = entry.title().as_str().trim().to_string();
        if title.is_empty() {
            continue;
        }
        let raw_content = entry
            .content()
            .and_then(|c| c.value())
            .filter(|c| !c.trim().is_empty())
            .or_else(|| entry.summary().map(|s| s.as_str()).filter(|s| !s.trim().is_empty()))
            .unwrap_or("");
        let summary = extract_summary(raw_content);
        let link = entry
            .links()
            .iter()
            .find(|l| l.rel() == "alternate")
            .or_else(|| entry.links().first())
            .map(|l| l.href().to_string())
            .filter(|l| is_valid_feed(l))
            .unwrap_or_else(|| extract_tail_link(raw_content));
        let time = rel_time_from_utc(
            entry
                .published()
                .unwrap_or_else(|| entry.updated())
                .with_timezone(&chrono::Utc),
        );
        items.push(NewsItem { title, time, summary, link });
    }
    Some(items)
}

/// 解析 RSS 2.0 或 Atom；两者都失败时返回错误，便于上层区分「网络失败」与「无内容」。
fn parse_feed(body: &str) -> Result<Vec<NewsItem>, String> {
    if let Some(items) = parse_rss(body) {
        return Ok(items);
    }
    if let Some(items) = parse_atom(body) {
        return Ok(items);
    }
    Err("无法解析订阅源内容".into())
}

pub fn fetch_news(settings: &AppSettings) -> Result<Vec<NewsItem>, String> {
    let feeds = collect_feeds(settings);
    if let Ok(c) = cache().lock() {
        if let Some(cache) = c.as_ref() {
            if cache.feeds == feeds && cache.at.elapsed() < NEWS_CACHE_TTL && !cache.items.is_empty() {
                return Ok(cache.items.clone());
            }
        }
    }
    if feeds.is_empty() {
        return Ok(Vec::new());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| Client::new());
    let mut items = Vec::new();
    let mut failed = 0usize;
    for feed in &feeds {
        let body = client
            .get(feed)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.text());
        match body {
            Ok(body) => match parse_feed(&body) {
                Ok(mut parsed) => items.append(&mut parsed),
                Err(_) => failed += 1,
            },
            Err(_) => failed += 1,
        }
    }
    items.truncate(100);
    if items.is_empty() && failed > 0 {
        return Err(format!("新闻拉取失败（{}/{} 个源不可用），请检查网络或订阅地址", failed, feeds.len()));
    }
    if !items.is_empty() {
        if let Ok(mut c) = cache().lock() {
            *c = Some(Cache { at: Instant::now(), feeds, items: items.clone() });
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tail_note() {
        assert_eq!(extract_summary("正文内容。查看全文 »"), "正文内容。");
        assert_eq!(extract_summary("文中提到阅读更多内容，这是正文。"), "文中提到阅读更多内容，这是正文。");
    }

    #[test]
    fn extracts_tail_link() {
        let raw = r#"正文。<a href=&#34;https://example.com/a&#34;>查看全文</a>"#;
        assert_eq!(extract_tail_link(raw), "https://example.com/a");
    }

    #[test]
    fn parses_atom_feed() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>示例</title>
  <id>urn:uuid:1</id>
  <updated>2026-12-22T10:00:00Z</updated>
  <entry>
    <title>Atom 条目</title>
    <id>urn:uuid:2</id>
    <updated>2026-12-22T10:00:00Z</updated>
    <published>2026-12-22T09:00:00Z</published>
    <link rel="alternate" href="https://example.com/post/1"/>
    <summary>摘要内容</summary>
  </entry>
</feed>"#;
        let items = parse_feed(xml).expect("atom feed should parse");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Atom 条目");
        assert_eq!(items[0].link, "https://example.com/post/1");
        assert_eq!(items[0].summary, "摘要内容");
        assert_ne!(items[0].time, "最近");
    }

    #[test]
    fn parses_rss_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>示例</title><link>https://example.com</link><description>d</description>
<item><title>RSS 条目</title><link>https://example.com/a</link><description>正文。查看全文</description><pubDate>Tue, 22 Dec 2026 09:00:00 GMT</pubDate></item>
</channel></rss>"#;
        let items = parse_feed(xml).expect("rss feed should parse");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "RSS 条目");
        assert_eq!(items[0].summary, "正文。");
    }

    #[test]
    fn invalid_feed_returns_error() {
        assert!(parse_feed("<html>not a feed</html>").is_err());
    }
}
