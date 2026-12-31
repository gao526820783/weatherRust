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
    /// 整窗极轻提亮层（不是毛玻璃，仅提供一层通透感）。
    pub surface: egui::Color32,
    /// 卡片填充层，与背景拉开层次，替代描边。
    pub card: egui::Color32,
    /// 细分隔线。
    pub divider: egui::Color32,
    pub window_fill: egui::Color32,
    pub is_dark: bool,
}

fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::WHITE)
}

/// 语义化设计令牌：现代清新的天空渐变 + 极轻层级，克制描边与厚重色块。
pub fn theme_tokens(
    theme: WeatherTheme,
    accent_scheme: &str,
    festival: Option<&str>,
) -> ThemeTokens {
    let (bg_top, bg_bottom, default_accent, is_dark) = match theme {
        WeatherTheme::Cloudy => ("#EEF8FF", "#C7E3FA", "#0284C7", false),
        WeatherTheme::Rain => ("#7FA9C8", "#4C7698", "#E0F2FE", true),
        WeatherTheme::Snow => ("#F6FBFF", "#D9ECFA", "#0284C7", false),
        WeatherTheme::Thunder => ("#706B96", "#47436B", "#D8D4FF", true),
        WeatherTheme::Night => ("#2D486C", "#162A46", "#7DD3FC", true),
    };
    // 强调色按明暗各给一套，保证浅底与深底都保持 4.5:1 以上的文字对比。
    let accent = match (is_dark, accent_scheme) {
        (false, "green") => "#0D9488",
        (false, "orange") => "#D97706",
        (false, "gray") => "#475569",
        (false, "blue") => "#0284C7",
        (true, "green") => "#2DD4BF",
        (true, "orange") => "#FBBF24",
        (true, "gray") => "#B6C6D8",
        (true, "blue") => "#38BDF8",
        _ => default_accent,
    };
    let accent = match (is_dark, festival) {
        (false, Some("chunjie")) => "#DC2626",
        (false, Some("yuanxiao")) => "#EA580C",
        (false, Some("duanwu")) => "#0D9488",
        (false, Some("zhongqiu")) => "#B45309",
        (false, Some("guoqing")) => "#DC2626",
        (false, Some("jizhe")) => "#0369A1",
        (false, Some("shengdan")) => "#DC2626",
        (true, Some("chunjie")) => "#FCA5A5",
        (true, Some("yuanxiao")) => "#FDBA74",
        (true, Some("duanwu")) => "#5EEAD4",
        (true, Some("zhongqiu")) => "#FCD34D",
        (true, Some("guoqing")) => "#FCA5A5",
        (true, Some("jizhe")) => "#7DD3FC",
        (true, Some("shengdan")) => "#FCA5A5",
        _ => accent,
    };
    let (text, text_muted, surface, card, divider, window_fill) = if is_dark {
        (
            egui::Color32::from_rgb(244, 249, 255),
            egui::Color32::from_rgb(190, 211, 230),
            egui::Color32::from_white_alpha(12),
            egui::Color32::from_white_alpha(30),
            egui::Color32::from_white_alpha(32),
            egui::Color32::from_rgb(27, 46, 72),
        )
    } else {
        (
            egui::Color32::from_rgb(15, 23, 42),
            egui::Color32::from_rgb(74, 98, 122),
            egui::Color32::from_white_alpha(28),
            egui::Color32::from_white_alpha(168),
            egui::Color32::from_rgba_unmultiplied(15, 52, 92, 26),
            egui::Color32::from_rgb(240, 249, 255),
        )
    };
    ThemeTokens {
        bg_top: c(bg_top),
        bg_bottom: c(bg_bottom),
        accent: c(accent),
        text,
        text_muted,
        surface,
        card,
        divider,
        window_fill,
        is_dark,
    }
}
