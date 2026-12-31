//! 本地配置：沿用原 Tauri 版本的 settings.json 结构，兼容旧路径。

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ReminderFlags {
    pub rain: bool,
    pub snow: bool,
    pub temp_drop: bool,
    pub severe: bool,
}

impl Default for ReminderFlags {
    fn default() -> Self {
        Self { rain: true, snow: true, temp_drop: false, severe: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimeReminder {
    pub time: String,
    pub summary: bool,
    pub on: bool,
    #[serde(default = "default_cycle")]
    pub cycle: String,
}

pub fn default_cycle() -> String {
    "daily".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderCycle {
    Daily,
    Workday,
    Weekly(u32),
    Every(u32),
}

impl ReminderCycle {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Self::Daily),
            "workday" => Some(Self::Workday),
            _ => {
                if let Some(n) = s.strip_prefix("weekly:") {
                    let n: u32 = n.parse().ok()?;
                    (1..=7).contains(&n).then_some(Self::Weekly(n))
                } else if let Some(n) = s.strip_prefix("every:") {
                    let n: u32 = n.parse().ok()?;
                    (1..=23).contains(&n).then_some(Self::Every(n))
                } else {
                    None
                }
            }
        }
    }

    pub fn label(s: &str) -> &'static str {
        match Self::parse(s) {
            Some(Self::Daily) => "每天",
            Some(Self::Workday) => "工作日",
            Some(Self::Weekly(1)) => "每周一",
            Some(Self::Weekly(2)) => "每周二",
            Some(Self::Weekly(3)) => "每周三",
            Some(Self::Weekly(4)) => "每周四",
            Some(Self::Weekly(5)) => "每周五",
            Some(Self::Weekly(6)) => "每周六",
            Some(Self::Weekly(7)) => "每周日",
            Some(Self::Every(n)) => match n {
                1 => "每 1 小时",
                2 => "每 2 小时",
                3 => "每 3 小时",
                4 => "每 4 小时",
                6 => "每 6 小时",
                8 => "每 8 小时",
                12 => "每 12 小时",
                _ => "自定义间隔",
            },
            Some(ReminderCycle::Weekly(_)) => "自定义",
            None => "每天",
        }
    }

    /// 用自然语言说明一条提醒何时触发，供设置页解释「时间 + 重复周期」的组合含义。
    pub fn describe(cycle: &str, time: &str) -> String {
        let Some(c) = Self::parse(cycle) else {
            return format!("每天 {} 推送一次天气通知", time);
        };
        match c {
            Self::Daily => format!("每天 {} 推送一次天气通知", time),
            Self::Workday => format!("工作日 {} 推送一次天气通知", time),
            Self::Weekly(w) => {
                let name = ["一", "二", "三", "四", "五", "六", "日"][(w - 1) as usize];
                format!("每周{} {} 推送一次天气通知", name, time)
            }
            Self::Every(n) => format!("从 {} 起每隔 {} 小时推送一次天气通知", time, n),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FixedSource {
    pub name: String,
    pub url: String,
    pub on: bool,
}

pub fn default_fixed_sources() -> Vec<FixedSource> {
    vec![
        FixedSource { name: "少数派".into(), url: "https://sspai.com/feed".into(), on: true },
        FixedSource { name: "36氪".into(), url: "https://36kr.com/feed".into(), on: true },
        FixedSource { name: "知乎".into(), url: "https://www.zhihu.com/rss".into(), on: true },
        FixedSource { name: "IT之家".into(), url: "https://ithome.com/rss/".into(), on: true },
        FixedSource { name: "掘金".into(), url: "https://juejin.cn/rss".into(), on: true },
        FixedSource { name: "华尔街日报".into(), url: "https://feeds.a.dj.com/rss/RSSWorldNews.xml".into(), on: false },
        FixedSource { name: "V2EX".into(), url: "https://www.v2ex.com/index.xml".into(), on: false },
        FixedSource { name: "Hacker News".into(), url: "https://hnrss.org/frontpage".into(), on: false },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub city: String,
    pub reminders: ReminderFlags,
    pub time_reminders: Vec<TimeReminder>,
    pub rss_feeds: Vec<String>,
    pub fixed_sources: Vec<FixedSource>,
    pub festival_skin_enabled: bool,
    pub show_lunar: bool,
    pub show_week_label: bool,
    pub color_scheme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            city: "南昌".into(),
            reminders: ReminderFlags::default(),
            time_reminders: vec![
                TimeReminder { time: "07:30".into(), summary: true, on: true, cycle: default_cycle() },
                TimeReminder { time: "21:00".into(), summary: false, on: true, cycle: default_cycle() },
            ],
            rss_feeds: vec!["https://sspai.com/feed".into()],
            fixed_sources: default_fixed_sources(),
            festival_skin_enabled: true,
            show_lunar: true,
            show_week_label: false,
            color_scheme: "blue".into(),
        }
    }
}

pub const REMINDER_MAX: usize = 5;
pub const RSS_MAX: usize = 5;

fn config_dir() -> PathBuf {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("mywether");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn legacy_config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("com.example.mywether"))
}

pub fn load_settings() -> AppSettings {
    let current = config_dir().join("settings.json");
    let legacy = legacy_config_dir().map(|d| d.join("settings.json"));
    for path in std::iter::once(current).chain(legacy) {
        if let Ok(txt) = fs::read_to_string(&path) {
            if let Ok(s) = serde_json::from_str::<AppSettings>(&txt) {
                return s;
            }
        }
    }
    AppSettings::default()
}

/// 原子写入：先写同目录临时文件并落盘，再 rename 覆盖目标文件，避免写到一半崩溃损坏配置。
fn write_atomic(path: &Path, content: &str) {
    let tmp = path.with_extension("json.tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

pub fn save_settings(settings: &AppSettings) {
    let path = config_dir().join("settings.json");
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        write_atomic(&path, &json);
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
pub struct WindowPos {
    pub x: i32,
    pub y: i32,
}

pub fn load_window_pos() -> Option<WindowPos> {
    let legacy = legacy_config_dir().map(|d| d.join("window_pos.json"));
    for path in std::iter::once(config_dir().join("window_pos.json")).chain(legacy) {
        if let Ok(txt) = fs::read_to_string(path) {
            if let Ok(p) = serde_json::from_str::<WindowPos>(&txt) {
                return Some(p);
            }
        }
    }
    None
}

pub fn save_window_pos(pos: WindowPos) {
    let path = config_dir().join("window_pos.json");
    if let Ok(json) = serde_json::to_string(&pos) {
        write_atomic(&path, &json);
    }
}

/// 校验并规范化新增 RSS 地址。
pub fn validate_rss(settings: &AppSettings, url: &str) -> Result<String, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("请输入以 http(s):// 开头的 RSS Feed 地址".into());
    }
    if settings.rss_feeds.iter().any(|u| u == &url) {
        return Err("该地址已添加".into());
    }
    if settings.rss_feeds.len() >= RSS_MAX {
        return Err(format!("最多订阅 {} 个 RSS 源", RSS_MAX));
    }
    Ok(url)
}

/// 校验并规范化新增时间提醒。
pub fn validate_reminder(time: &str, cycle: &str) -> Result<String, String> {
    if ReminderCycle::parse(cycle).is_none() {
        return Err("重复周期无效".into());
    }
    let raw = time.trim();
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() == 2 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_digit())) {
        let h: u32 = parts[0].parse().unwrap_or(24);
        let m: u32 = parts[1].parse().unwrap_or(60);
        if h < 24 && m < 60 {
            return Ok(format!("{:02}:{:02}", h, m));
        }
    }
    Err("时间格式应为 HH:MM（00:00–23:59）".into())
}
