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
    /// 高光描边，只用于窗沿与必要分隔。
    pub stroke: egui::Color32,
    /// 细分隔线。
    pub divider: egui::Color32,
    pub window_fill: egui::Color32,
    pub is_dark: bool,
}

fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::WHITE)
}

/// 语义化设计令牌：通透渐变 + 明确层级，不依赖模糊/重特效。
pub fn theme_tokens(
    theme: WeatherTheme,
    accent_scheme: &str,
    festival: Option<&str>,
) -> ThemeTokens {
    let (bg_top, bg_bottom, default_accent, is_dark) = match theme {
        WeatherTheme::Cloudy => ("#DCEBFC", "#9CC0E8", "#1769D1", false),
        WeatherTheme::Rain => ("#2E4A6B", "#16283F", "#5CA8FF", true),
        WeatherTheme::Snow => ("#EFF6FF", "#BBD8F5", "#0B84C7", false),
        WeatherTheme::Thunder => ("#3C3359", "#1B1730", "#A78BFA", true),
        WeatherTheme::Night => ("#182740", "#0A1222", "#7C92FF", true),
    };
    let accent = match accent_scheme {
        "green" => "#129461",
        "orange" => "#E07A16",
        "gray" => "#52657C",
        "blue" => "#1769D1",
        _ => default_accent,
    };
    let accent = match festival {
        Some("chunjie") => "#D0323B",
        Some("yuanxiao") => "#E05A18",
        Some("duanwu") => "#129461",
        Some("zhongqiu") => "#B45309",
        Some("guoqing") => "#C92A2A",
        Some("jizhe") => "#3F6EA6",
        Some("shengdan") => "#C73540",
        _ => accent,
    };
    let (text, text_muted, surface, card, stroke, divider, window_fill) = if is_dark {
        (
            egui::Color32::from_rgb(242, 246, 255),
            egui::Color32::from_rgb(172, 190, 214),
            egui::Color32::from_black_alpha(26),
            egui::Color32::from_white_alpha(24),
            egui::Color32::from_white_alpha(42),
            egui::Color32::from_white_alpha(26),
            egui::Color32::from_rgb(17, 28, 46),
        )
    } else {
        (
            egui::Color32::from_rgb(17, 34, 56),
            egui::Color32::from_rgb(82, 104, 132),
            egui::Color32::from_white_alpha(38),
            egui::Color32::from_white_alpha(150),
            egui::Color32::from_white_alpha(140),
            egui::Color32::from_rgba_unmultiplied(20, 50, 90, 28),
            egui::Color32::from_rgb(242, 248, 255),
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
        stroke,
        divider,
        window_fill,
        is_dark,
    }
}
