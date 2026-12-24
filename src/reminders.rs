//! 后端提醒定时器：天气变化 + 多条预设时间提醒（纯 Rust）。
//!
//! 定时器按整分钟边界对齐唤醒，只读取运行时共享的天气数据（由天气 Worker 每 30 分钟刷新），
//! 不再每分钟发起网络请求；时间提醒不依赖天气请求成功与否。

use crate::config::{AppSettings, ReminderCycle};
use crate::runtime::Shared;
use crate::weather::{self, WeatherData};
use chrono::{Datelike, Timelike};
use notify_rust::Notification;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct ReminderState {
    sent: HashMap<String, String>,
    preset_fired: HashSet<String>,
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn already_sent(state: &mut ReminderState, kind: &str) -> bool {
    let key = format!("{}|{}", kind, today());
    state.sent.get(kind).map(String::as_str) == Some(key.as_str())
}

fn mark_sent(state: &mut ReminderState, kind: &str) {
    state.sent.insert(kind.to_string(), format!("{}|{}", kind, today()));
}

/// 返回本轮触发的「周期槽位」；None 表示当前不是触发时刻。
/// 统一按「当天第几分钟」比较，兼容旧配置里未补零的时间（如 "8:00"）。
fn cycle_slot(cycle: &ReminderCycle, time: &str, minute_of_day: u32, weekday: u32) -> Option<u32> {
    let mut parts = time.split(':');
    let start_h: u32 = parts.next()?.trim().parse().ok()?;
    let start_m: u32 = parts.next()?.trim().parse().ok()?;
    if start_h >= 24 || start_m >= 60 {
        return None;
    }
    let start = start_h * 60 + start_m;
    match cycle {
        ReminderCycle::Daily => (minute_of_day == start).then_some(0),
        ReminderCycle::Workday => (weekday <= 5 && minute_of_day == start).then_some(0),
        ReminderCycle::Weekly(w) => (*w == weekday && minute_of_day == start).then_some(0),
        ReminderCycle::Every(n) => {
            if minute_of_day < start {
                return None;
            }
            let step = *n * 60;
            let elapsed = minute_of_day - start;
            elapsed.is_multiple_of(step).then_some(elapsed / step)
        }
    }
}

fn is_precip_code(code: i64, snow: bool) -> bool {
    if snow {
        matches!(code, 71 | 73 | 75 | 77 | 85 | 86)
    } else {
        matches!(code, 51 | 53 | 55 | 61 | 63 | 65 | 80 | 81 | 82 | 95 | 96 | 99)
    }
}

fn future_codes(w: &WeatherData, hours: usize) -> Vec<i64> {
    w.hourly.iter().take(hours).map(|h| h.weather_code).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReminderKind {
    Rain,
    Snow,
    Severe,
    TempDrop,
}

impl ReminderKind {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Rain => "rain",
            Self::Snow => "snow",
            Self::Severe => "severe",
            Self::TempDrop => "temp_drop",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Reminder {
    pub kind: ReminderKind,
    pub message: String,
}

pub fn evaluate(w: &WeatherData, settings: &AppSettings) -> Vec<Reminder> {
    let mut msgs = Vec::new();
    let codes2h = future_codes(w, 2);
    let r = &settings.reminders;
    if r.rain && codes2h.iter().any(|&c| is_precip_code(c, false)) {
        msgs.push(Reminder { kind: ReminderKind::Rain, message: "未来 2 小时有降水，记得带伞 ☔".into() });
    }
    if r.snow && codes2h.iter().any(|&c| is_precip_code(c, true)) {
        msgs.push(Reminder { kind: ReminderKind::Snow, message: "未来 2 小时可能下雪，注意保暖 ❄️".into() });
    }
    if r.severe && codes2h.iter().any(|&c| matches!(c, 95 | 96 | 99)) {
        msgs.push(Reminder { kind: ReminderKind::Severe, message: "未来 2 小时有雷暴等恶劣天气，注意安全 ⛈️".into() });
    }
    if r.temp_drop && w.hourly.len() >= 6 {
        let t0 = w.hourly[0].temperature;
        let t5 = w.hourly[5].temperature;
        if t0 - t5 >= 5.0 {
            msgs.push(Reminder {
                kind: ReminderKind::TempDrop,
                message: format!("未来 6 小时降温约 {:.0}°C，注意添衣 🧥", t0 - t5),
            });
        }
    }
    msgs
}

fn w_code_desc(code: i64) -> &'static str {
    match code {
        0 => "晴",
        1 | 2 => "多云",
        3 => "阴",
        45 | 48 => "雾",
        51 | 53 | 55 => "毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "雪粒",
        80..=82 => "阵雨",
        85 | 86 => "阵雪",
        95 | 96 | 99 => "雷暴",
        _ => "未知",
    }
}

fn preset_summary(w: &WeatherData) -> String {
    let now = chrono::Local::now();
    let date = now.format("%-m月%-d日").to_string();
    let week_idx = match now.format("%u").to_string().parse::<usize>().unwrap_or(7) {
        1 => 1,
        2 => 2,
        3 => 3,
        4 => 4,
        5 => 5,
        6 => 6,
        _ => 0,
    };
    let wd = ["日", "一", "二", "三", "四", "五", "六"][week_idx];
    let desc = w_code_desc(w.current.weather_code);
    let precip = if future_codes(w, 2).iter().any(|&c| is_precip_code(c, false)) {
        "未来 2 小时有降水"
    } else {
        "未来 2 小时无降水"
    };
    format!(
        "{} 星期{}\n{} {:.0}°C，{} {} 级\n{}",
        date,
        wd,
        desc,
        w.current.temperature,
        weather::wind_dir_text(w.current.wind_direction),
        weather::wind_level(w.current.wind_speed),
        precip
    )
}

fn preset_title(w: &WeatherData) -> String {
    format!("{} {:.0}°C", w_code_desc(w.current.weather_code), w.current.temperature)
}

fn send_notification(title: &str, body: &str) {
    // 便携程序没有注册开始菜单快捷方式（AppUserModelID），Windows 上只有 notify-rust
    // 默认的 PowerShell AUMID 能稳定弹出通知；自定义 AUMID 会被系统静默丢弃（实测）。
    // 这里不再吞掉错误，失败时在调试控制台输出原因。
    let mut notification = Notification::new();
    notification.summary(title).body(body);
    if let Err(e) = notification.show() {
        eprintln!("通知发送失败: {e}");
    }
}

/// 睡到下一个整分钟之后 250ms，避免 sleep 漂移累积导致跳过整分钟。
fn sleep_to_next_minute() {
    let now = chrono::Local::now();
    let ns_in_minute = now.second() as u64 * 1_000_000_000 + now.nanosecond() as u64;
    let remaining = 60_000_000_000u64.saturating_sub(ns_in_minute);
    std::thread::sleep(Duration::from_nanos(remaining) + Duration::from_millis(250));
}

/// 提醒循环：每个整分钟检查一次。天气提醒基于共享缓存数据；时间提醒始终独立触发。
pub fn run_loop(settings: Arc<Mutex<AppSettings>>, shared: Arc<Mutex<Shared>>) {
    let mut state = ReminderState::default();
    loop {
        sleep_to_next_minute();
        let snapshot = settings.lock().map(|s| s.clone()).unwrap_or_default();
        let weather_now: Option<WeatherData> =
            shared.lock().ok().and_then(|s| s.weather.clone());

        // 天气变化提醒：使用最新缓存的天气数据，不在这里发网络请求。
        if let Some(w) = weather_now.as_ref() {
            for m in evaluate(w, &snapshot) {
                let kind = m.kind.as_key();
                if !already_sent(&mut state, kind) {
                    send_notification(&snapshot.city, &m.message);
                    mark_sent(&mut state, kind);
                }
            }
        }

        // 预设时间提醒：不依赖天气数据是否可用，避免离线/超时导致漏提醒。
        let now = chrono::Local::now();
        let minute_of_day = now.hour() * 60 + now.minute();
        let weekday = now.weekday().num_days_from_monday() + 1;
        let day = today();
        let due: Vec<(crate::config::TimeReminder, u32)> = snapshot
            .time_reminders
            .iter()
            .filter_map(|r| {
                if !r.on {
                    return None;
                }
                let cycle = ReminderCycle::parse(&r.cycle)?;
                let slot = cycle_slot(&cycle, &r.time, minute_of_day, weekday)?;
                Some((r.clone(), slot))
            })
            .collect();
        for (r, slot) in due {
            let key = format!("{}|{}|{}|{}", r.time, r.cycle, day, slot);
            if !state.preset_fired.contains(&key) {
                let body = match weather_now.as_ref() {
                    Some(w) => {
                        if r.summary {
                            preset_summary(w)
                        } else {
                            preset_title(w)
                        }
                    }
                    None => "天气数据暂不可用，请稍后查看".to_string(),
                };
                send_notification(&snapshot.city, &body);
                state.preset_fired.insert(key);
            }
        }
        state.preset_fired.retain(|k| k.split('|').nth(2) == Some(day.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather_with_codes(codes: &[i64]) -> WeatherData {
        WeatherData {
            current: weather::CurrentWeather {
                temperature: 20.0,
                humidity: 50.0,
                weather_code: 0,
                wind_speed: 10.0,
                wind_direction: 90.0,
                is_day: true,
            },
            hourly: codes
                .iter()
                .map(|&c| weather::HourlyItem {
                    time: "2026-12-16T12:00".into(),
                    temperature: 20.0,
                    weather_code: c,
                    precipitation_probability: 0,
                })
                .collect(),
            daily: Vec::new(),
            updated_at: "12:00".into(),
            city: "测试".into(),
        }
    }

    #[test]
    fn reminder_keys_are_stable() {
        let w = weather_with_codes(&[95, 95]);
        let mut s = AppSettings::default();
        s.reminders.severe = true;
        let msgs = evaluate(&w, &s);
        assert!(msgs.iter().any(|m| m.kind == ReminderKind::Rain));
        assert!(msgs.iter().any(|m| m.kind == ReminderKind::Severe));
    }

    #[test]
    fn cycles_match() {
        assert_eq!(cycle_slot(&ReminderCycle::Daily, "09:00", 540, 6), Some(0));
        assert_eq!(cycle_slot(&ReminderCycle::Daily, "9:00", 540, 6), Some(0));
        assert_eq!(cycle_slot(&ReminderCycle::Daily, "09:00", 541, 6), None);
        assert_eq!(cycle_slot(&ReminderCycle::Workday, "09:00", 540, 6), None);
        assert_eq!(cycle_slot(&ReminderCycle::Workday, "09:00", 540, 5), Some(0));
        assert_eq!(cycle_slot(&ReminderCycle::Weekly(3), "09:00", 540, 3), Some(0));
        assert_eq!(cycle_slot(&ReminderCycle::Weekly(3), "09:00", 540, 4), None);
        assert_eq!(cycle_slot(&ReminderCycle::Every(2), "09:00", 660, 3), Some(1));
        assert_eq!(cycle_slot(&ReminderCycle::Every(2), "09:00", 480, 3), None);
        assert_eq!(cycle_slot(&ReminderCycle::Daily, "25:00", 540, 3), None);
    }
}
