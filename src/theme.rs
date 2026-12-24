//! 天气主题与 WMO 文案（与旧版前端 theme.ts 语义一致）。

use chrono::Timelike;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherTheme {
    #[default]
    Cloudy,
    Rain,
    Snow,
    Thunder,
    Night,
}

pub fn code_to_theme(code: i64, is_night: bool) -> WeatherTheme {
    if matches!(code, 0 | 1 | 2 | 3 | 45 | 48) {
        return if is_night { WeatherTheme::Night } else { WeatherTheme::Cloudy };
    }
    if matches!(code, 51 | 53 | 55 | 61 | 63 | 65 | 80 | 81 | 82) {
        return WeatherTheme::Rain;
    }
    if matches!(code, 71 | 73 | 75 | 77 | 85 | 86) {
        return WeatherTheme::Snow;
    }
    if matches!(code, 95 | 96 | 99) {
        return WeatherTheme::Thunder;
    }
    if is_night {
        WeatherTheme::Night
    } else {
        WeatherTheme::Cloudy
    }
}

pub fn is_night_now() -> bool {
    matches!(chrono::Local::now().hour(), 19..=23 | 0..=5)
}

pub fn describe(code: i64, is_night: bool) -> (&'static str, &'static str) {
    // 只有晴天才在夜间显示月亮；多云/阴/雾保持原有文案。
    if is_night && code == 0 {
        return ("晴", "月");
    }
    match code {
        0 => ("晴", "日"),
        1 | 2 => ("多云", "云"),
        3 => ("阴", "阴"),
        45 | 48 => ("雾", "雾"),
        51 | 53 | 55 => ("毛毛雨", "雨"),
        61 => ("小雨", "雨"),
        63 => ("中雨", "雨"),
        65 => ("大雨", "雨"),
        71 => ("小雪", "雪"),
        73 => ("中雪", "雪"),
        75 => ("大雪", "雪"),
        77 => ("雪粒", "雪"),
        80..=82 => ("阵雨", "雨"),
        85 | 86 => ("阵雪", "雪"),
        95 | 96 | 99 => ("雷暴", "雷"),
        _ => ("未知", "温"),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub bg_top: egui::Color32,
    pub bg_bottom: egui::Color32,
    pub accent: egui::Color32,
    pub text: egui::Color32,
    pub text_muted: egui::Color32,
    pub surface: egui::Color32,
    pub window_fill: egui::Color32,
    pub stroke: egui::Color32,
    pub is_dark: bool,
}

fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::WHITE)
}

/// 语义化设计令牌：背景 / 强调 / 文字 / 表面 成套返回，避免夜间主题沿用深色文字。
pub fn theme_tokens(
    theme: WeatherTheme,
    accent_scheme: &str,
    festival: Option<&str>,
) -> ThemeTokens {
    let (bg_top, bg_bottom, default_accent, is_dark) = match theme {
        WeatherTheme::Cloudy => ("#e8eef7", "#93a8c4", "#5b6b80", false),
        WeatherTheme::Rain => ("#7e97b5", "#46586f", "#60a5fa", true),
        WeatherTheme::Snow => ("#f2f8ff", "#a9c6e8", "#0ea5e9", false),
        WeatherTheme::Thunder => ("#9d8fbd", "#4c4268", "#a78bfa", true),
        WeatherTheme::Night => ("#1b2740", "#0a0f1c", "#818cf8", true),
    };
    let accent = match accent_scheme {
        "green" => "#22c55e",
        "orange" => "#f59e0b",
        "gray" => "#64748b",
        "blue" => "#3b82f6",
        _ => default_accent,
    };
    let accent = match festival {
        Some("chunjie") => "#dc2626",
        Some("yuanxiao") => "#ea580c",
        Some("duanwu") => "#16a34a",
        Some("zhongqiu") => "#b45309",
        Some("guoqing") => "#b91c1c",
        Some("jizhe") => "#3f6ea6",
        Some("shengdan") => "#047857",
        _ => accent,
    };
    let (text, text_muted, surface, stroke, window_fill) = if is_dark {
        (
            egui::Color32::from_rgb(238, 242, 249),
            egui::Color32::from_rgb(179, 191, 210),
            egui::Color32::from_rgba_unmultiplied(15, 23, 42, 150),
            egui::Color32::from_white_alpha(50),
            egui::Color32::from_rgb(15, 23, 42),
        )
    } else {
        (
            egui::Color32::from_rgb(31, 41, 55),
            egui::Color32::from_rgb(100, 116, 139),
            egui::Color32::from_white_alpha(46),
            egui::Color32::from_white_alpha(80),
            egui::Color32::from_rgb(250, 250, 252),
        )
    };
    ThemeTokens {
        bg_top: c(bg_top),
        bg_bottom: c(bg_bottom),
        accent: c(accent),
        text,
        text_muted,
        surface,
        window_fill,
        stroke,
        is_dark,
    }
}
