//! Open-Meteo 天气数据（无 WebView / Tauri 依赖）。

use crate::cities;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

pub const WIND_DIRS: [&str; 8] = ["北", "东北", "东", "东南", "南", "西南", "西", "西北"];

pub fn wind_dir_text(deg: f64) -> String {
    let idx = ((deg / 45.0).round() as usize) % 8;
    format!("{}风", WIND_DIRS[idx])
}

pub fn wind_level(speed_kmh: f64) -> u32 {
    let levels = [1.0, 6.0, 12.0, 20.0, 29.0, 39.0, 50.0, 62.0, 75.0, 89.0, 103.0, 117.0];
    let mut lvl = 0u32;
    for (i, t) in levels.iter().enumerate() {
        if speed_kmh >= *t {
            lvl = i as u32 + 1;
        }
    }
    lvl
}

pub fn feels_like(temperature: f64, humidity: f64, wind_speed_kmh: f64) -> i64 {
    let rh = humidity.clamp(0.0, 100.0);
    let e = (rh / 100.0) * 6.105 * ((17.27 * temperature) / (237.7 + temperature)).exp();
    (temperature + 0.33 * e - 0.7 * wind_speed_kmh - 4.0).round() as i64
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CurrentWeather {
    pub temperature: f64,
    pub humidity: f64,
    pub weather_code: i64,
    pub wind_speed: f64,
    pub wind_direction: f64,
    pub is_day: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HourlyItem {
    pub time: String,
    pub temperature: f64,
    pub weather_code: i64,
    pub precipitation_probability: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DailyItem {
    pub date: String,
    pub weather_code: i64,
    pub temp_max: f64,
    pub temp_min: f64,
    pub precipitation_probability: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct WeatherData {
    pub current: CurrentWeather,
    pub hourly: Vec<HourlyItem>,
    pub daily: Vec<DailyItem>,
    pub updated_at: String,
    pub city: String,
}

#[derive(Debug, Deserialize)]
struct OmForecast {
    current: OmCurrent,
    hourly: OmHourly,
    daily: Option<OmDaily>,
}

#[derive(Debug, Deserialize)]
struct OmCurrent {
    time: String,
    temperature_2m: f64,
    relative_humidity_2m: f64,
    weather_code: i64,
    wind_speed_10m: f64,
    wind_direction_10m: f64,
    is_day: i64,
}

#[derive(Debug, Deserialize)]
struct OmHourly {
    time: Vec<String>,
    temperature_2m: Vec<f64>,
    weather_code: Vec<i64>,
    #[serde(default)]
    precipitation_probability: Option<Vec<Option<i64>>>,
}

#[derive(Debug, Deserialize)]
struct OmDaily {
    time: Vec<String>,
    weather_code: Vec<i64>,
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
    #[serde(default)]
    precipitation_probability_max: Option<Vec<Option<i64>>>,
}

fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("HTTP client")
    })
}

/// 按 UTF-8 字节做 percent-encoding（非 ASCII 字符必须按字节编码，不能按 Unicode 码点）。
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn geocode(city: &str) -> Result<(f64, f64), String> {
    if let Some(c) = cities::coords(city) {
        return Ok(c);
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh&format=json",
        urlencode(city)
    );
    let resp: serde_json::Value = client().get(&url).send().map_err(|e| e.to_string())?.json().map_err(|e| e.to_string())?;
    let first = resp
        .get("results")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "城市未找到".to_string())?;
    let lat = first.get("latitude").and_then(|v| v.as_f64()).ok_or_else(|| "城市未找到".to_string())?;
    let lon = first.get("longitude").and_then(|v| v.as_f64()).ok_or_else(|| "城市未找到".to_string())?;
    Ok((lat, lon))
}

pub fn fetch_weather(city: &str) -> Result<WeatherData, String> {
    let (lat, lon) = geocode(city)?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m,wind_direction_10m,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=Asia/Shanghai&forecast_days=7",
        lat, lon
    );
    let om: OmForecast = client().get(&url).send().map_err(|e| e.to_string())?.json().map_err(|e| e.to_string())?;

    let now_hour = om
        .current
        .time
        .get(..13)
        .map(|s| format!("{}:00", s))
        .unwrap_or_else(|| {
            let beijing = chrono::FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
            chrono::Utc::now().with_timezone(&beijing).format("%Y-%m-%dT%H:00").to_string()
        });
    let start = om.hourly.time.iter().position(|t| t.as_str() >= now_hour.as_str()).unwrap_or(0);
    let n = om.hourly.time.len().min(om.hourly.temperature_2m.len()).min(om.hourly.weather_code.len());
    let end = (start + 24).min(n);
    let hourly = (start..end)
        .map(|i| HourlyItem {
            time: om.hourly.time[i].clone(),
            temperature: om.hourly.temperature_2m[i],
            weather_code: om.hourly.weather_code[i],
            precipitation_probability: om
                .hourly
                .precipitation_probability
                .as_ref()
                .and_then(|v| v.get(i).copied().flatten())
                .unwrap_or(0),
        })
        .collect();

    let daily = om
        .daily
        .as_ref()
        .map(|d| {
            (0..d.time.len())
                .map(|i| DailyItem {
                    date: d.time[i].clone(),
                    weather_code: d.weather_code.get(i).copied().unwrap_or(0),
                    temp_max: d.temperature_2m_max.get(i).copied().unwrap_or(0.0),
                    temp_min: d.temperature_2m_min.get(i).copied().unwrap_or(0.0),
                    precipitation_probability: d
                        .precipitation_probability_max
                        .as_ref()
                        .and_then(|v| v.get(i).copied().flatten())
                        .unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(WeatherData {
        current: CurrentWeather {
            temperature: om.current.temperature_2m,
            humidity: om.current.relative_humidity_2m,
            weather_code: om.current.weather_code,
            wind_speed: om.current.wind_speed_10m,
            wind_direction: om.current.wind_direction_10m,
            is_day: om.current.is_day == 1,
        },
        hourly,
        daily,
        updated_at: chrono::Local::now().format("%H:%M").to_string(),
        city: city.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_helpers() {
        assert_eq!(wind_dir_text(0.0), "北风");
        assert_eq!(wind_dir_text(90.0), "东风");
        assert_eq!(wind_level(15.0), 3);
    }

    #[test]
    fn urlencode_uses_utf8_bytes() {
        assert_eq!(urlencode("南昌"), "%E5%8D%97%E6%98%8C");
        assert_eq!(urlencode("New York"), "New%20York");
        assert_eq!(urlencode("a-b_c.d~"), "a-b_c.d~");
    }

    #[test]
    fn live_fetch_if_network_available() {
        // 网络不可用时跳过，不把 CI / 离线环境判成失败。
        if let Ok(w) = fetch_weather("昆明") {
            assert!(!w.hourly.is_empty());
            assert!(!w.daily.is_empty());
        }
    }
}
