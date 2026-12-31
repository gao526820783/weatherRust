//! 农历 / 节气 / 法定节假日（离线数据）与节日皮肤匹配。

use lunar_rust::lunar::LunarRefHelper;
use lunar_rust::solar::{self, SolarRefHelper};
use chrono::Datelike;
use serde::Deserialize;
use std::sync::OnceLock;

const HOLIDAYS_JSON: &str = include_str!("../data/chinese-days.json");

#[derive(Debug, Deserialize)]
struct HolidayData {
    holidays: std::collections::HashMap<String, String>,
    workdays: std::collections::HashMap<String, String>,
    #[serde(default, rename = "inLieuDays")]
    in_lieu_days: std::collections::HashMap<String, String>,
}

fn holidays() -> &'static HolidayData {
    static DATA: OnceLock<HolidayData> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(HOLIDAYS_JSON).expect("chinese-days.json 解析失败")
    })
}

#[derive(Debug, Clone)]
pub struct DayCell {
    pub day: u32,
    pub is_current_month: bool,
    pub is_today: bool,
    pub lunar_text: String,
    #[allow(dead_code)]
    pub festival: Option<String>,
    pub is_holiday: bool,
    pub is_makeup_workday: bool,
    pub iso: String,
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct FestivalDef {
    pub key: &'static str,
    pub name: &'static str,
    pub accent: &'static str,
    pub deco: &'static str,
    pub badge: &'static str,
}

const FESTIVALS: &[FestivalDef] = &[
    FestivalDef { key: "chunjie", name: "春节", accent: "#dc2626", deco: "🧧", badge: "新春快乐" },
    FestivalDef { key: "yuanxiao", name: "元宵节", accent: "#ea580c", deco: "🏮", badge: "元宵团圆" },
    FestivalDef { key: "duanwu", name: "端午节", accent: "#16a34a", deco: "🐲", badge: "端午安康" },
    FestivalDef { key: "zhongqiu", name: "中秋节", accent: "#b45309", deco: "🌙", badge: "中秋团圆" },
    FestivalDef { key: "guoqing", name: "国庆节", accent: "#b91c1c", deco: "🇨🇳", badge: "国庆快乐" },
    FestivalDef { key: "jizhe", name: "记者节", accent: "#3f6ea6", deco: "🖊️", badge: "记者节快乐" },
    FestivalDef { key: "shengdan", name: "圣诞节", accent: "#047857", deco: "🎄", badge: "圣诞快乐" },
];

fn iso(y: i32, m: u32, d: u32) -> String {
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    // m 为 1..12；用下个月的第 0 天求本月天数
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    chrono::NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(30)
}

fn weekday_sunday_index(y: i32, m: u32, d: u32) -> u32 {
    chrono::NaiveDate::from_ymd_opt(y, m, d)
        .map(|d| (d.weekday().num_days_from_monday() + 1) % 7)
        .unwrap_or(0)
}

fn lunar_info(y: i32, m: u32, d: u32) -> (String, Option<String>, Option<String>) {
    let so = solar::from_ymd(y as i64, m as i64, d as i64);
    let lu = so.get_lunar();
    let term = lu.get_jie_qi();
    let term = if term.is_empty() { None } else { Some(term) };
    let mut festival = lu
        .get_festivals()
        .into_iter()
        .next()
        .or_else(|| so.get_festivals().into_iter().next());
    if festival.as_deref() == Some("春节") {
        festival = Some("春节".into());
    }
    let day_cn = lu.get_day_in_chinese();
    let mut text = if day_cn == "初一" {
        format!("{}月", lu.get_month_in_chinese())
    } else {
        day_cn
    };
    if let Some(t) = &term {
        text = t.clone();
    }
    (text, festival, term)
}

fn holiday_status(y: i32, m: u32, d: u32) -> (bool, bool) {
    let key = iso(y, m, d);
    let data = holidays();
    let official = data.holidays.contains_key(&key) || data.in_lieu_days.contains_key(&key);
    let weekend = matches!(weekday_sunday_index(y, m, d), 0 | 6);
    let makeup = weekend && data.workdays.contains_key(&key);
    (official, makeup)
}

/// 生成周日开头的 6 行（最多 42 格）月历。
pub fn month_cells(year: i32, month: u32) -> Vec<DayCell> {
    let today = chrono::Local::now().date_naive();
    let (py, pm) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let prev_days = days_in_month(py, pm);
    let cur_days = days_in_month(year, month);
    let first_wd = weekday_sunday_index(year, month, 1);
    let mut cells = Vec::with_capacity(42);

    for i in (0..first_wd).rev() {
        let d = prev_days - i;
        let (text, festival, _) = lunar_info(py, pm, d);
        let (hol, makeup) = holiday_status(py, pm, d);
        cells.push(DayCell {
            day: d,
            is_current_month: false,
            is_today: false,
            lunar_text: text,
            festival,
            is_holiday: hol,
            is_makeup_workday: makeup,
            iso: iso(py, pm, d),
        });
    }
    for d in 1..=cur_days {
        let (text, festival, _) = lunar_info(year, month, d);
        let (hol, makeup) = holiday_status(year, month, d);
        cells.push(DayCell {
            day: d,
            is_current_month: true,
            is_today: today.year() == year && today.month() == month && today.day() == d,
            lunar_text: text,
            festival,
            is_holiday: hol,
            is_makeup_workday: makeup,
            iso: iso(year, month, d),
        });
    }
    let next_count = (42 - cells.len() % 42) % 42;
    for d in 1..=next_count {
        let d = d as u32;
        let (text, festival, _) = lunar_info(ny, nm, d);
        let (hol, makeup) = holiday_status(ny, nm, d);
        cells.push(DayCell {
            day: d,
            is_current_month: false,
            is_today: false,
            lunar_text: text,
            festival,
            is_holiday: hol,
            is_makeup_workday: makeup,
            iso: iso(ny, nm, d),
        });
    }
    if cells.len() % 7 != 0 {
        cells.truncate((cells.len() / 7) * 7);
    }
    cells
}

/// 指定日期的农历 / 节气 / 节日 / 假日状态，供日历底部描述使用。
#[derive(Debug, Clone)]
pub struct DayInfo {
    pub month: u32,
    pub day: u32,
    pub lunar: String,
    pub term: String,
    pub festival: Option<String>,
    pub is_holiday: bool,
    pub is_makeup_workday: bool,
    pub is_today: bool,
    pub weekday_cn: &'static str,
}

pub fn day_info(y: i32, m: u32, d: u32) -> DayInfo {
    let (_, festival, _) = lunar_info(y, m, d);
    let (is_holiday, is_makeup_workday) = holiday_status(y, m, d);
    let today = chrono::Local::now().date_naive();
    let so = solar::from_ymd(y as i64, m as i64, d as i64);
    let lu = so.get_lunar();
    let day_cn = lu.get_day_in_chinese();
    let lunar = format!("{}月{}", lu.get_month_in_chinese(), day_cn);
    let term = lu.get_jie_qi();
    let weekday_cn = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
        [weekday_sunday_index(y, m, d) as usize];
    DayInfo {
        month: m,
        day: d,
        lunar,
        term,
        festival,
        is_holiday,
        is_makeup_workday,
        is_today: today.year() == y && today.month() == m && today.day() == d,
        weekday_cn,
    }
}

/// 今天的农历文本（如「冬月十四」）与节气（如「冬至」），供日历底部说明使用。
pub fn today_lunar() -> (String, String) {
    let now = chrono::Local::now().date_naive();
    let so = solar::from_ymd(now.year() as i64, now.month() as i64, now.day() as i64);
    let lu = so.get_lunar();
    let lunar = format!("{}月{}", lu.get_month_in_chinese(), lu.get_day_in_chinese());
    let term = lu.get_jie_qi();
    (lunar, term)
}

/// 节日皮肤匹配：公历 + 农历混合。
pub fn festival_today() -> Option<FestivalDef> {
    let now = chrono::Local::now().date_naive();
    let so = solar::from_ymd(now.year() as i64, now.month() as i64, now.day() as i64);
    let lu = so.get_lunar();
    let solar_key = format!("{}-{}", now.month(), now.day());
    let lunar_key = format!("{}-{}", lu.get_month(), lu.get_day());
    for f in FESTIVALS {
        let hit = match f.key {
            "guoqing" | "jizhe" | "shengdan" => solar_key == match f.key {
                "guoqing" => "10-1",
                "jizhe" => "11-8",
                _ => "12-25",
            },
            "chunjie" => lunar_key == "1-1",
            "yuanxiao" => lunar_key == "1-15",
            "duanwu" => lunar_key == "5-5",
            "zhongqiu" => lunar_key == "8-15",
            _ => false,
        };
        if hit {
            return Some(*f);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_grid_is_week_aligned() {
        let cells = month_cells(2026, 12);
        assert_eq!(cells.len() % 7, 0);
        assert!(cells.iter().any(|c| c.is_today || !c.is_current_month));
    }

    #[test]
    fn holiday_data_loaded() {
        assert!(holidays().holidays.contains_key("2026-10-01"));
        assert!(holidays().workdays.contains_key("2026-10-10"));
    }

    #[test]
    fn lunar_label_smoke() {
        let (text, _, _) = lunar_info(2026, 2, 17);
        assert!(!text.is_empty());
    }
}
