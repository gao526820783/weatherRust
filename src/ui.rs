//! egui 界面：天气 / 日历 / 新闻三面板 + 窗口内设置弹层。

use chrono::Datelike;
use crate::calendar::{self, DayCell};
use crate::cities;
use crate::config::{AppSettings, ReminderCycle, RSS_MAX};
use crate::news::NewsItem;
use crate::runtime::Runtime;
use crate::theme::{self, ThemeTokens, WeatherTheme};
use crate::weather::{self, WeatherData};
use crate::{tray, window};
use eframe::egui::{
    self, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, Frame, Margin, RichText,
    ScrollArea, Sense, TextStyle, Vec2,
};
use eframe::egui::containers::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Weather,
    Calendar,
    News,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Hourly,
    Daily,
}

pub struct WidgetApp {
    runtime: Arc<Runtime>,
    tray: tray::Tray,
    tab: Tab,
    settings_open: bool,
    first_frame: bool,
    view: ViewMode,
    province: String,
    search_text: String,
    expanded_search: bool,
    new_rss: String,
    rss_error: String,
    new_time: String,
    new_cycle: String,
    reminder_error: String,
    /// 正在编辑的时间提醒草稿（行索引 + 输入内容），失焦时才校验提交，避免逐字输入被回退。
    time_draft: Option<(usize, String)>,
    calendar_year: i32,
    calendar_month: u32,
    selected_iso: Option<String>,
    /// 展开的新闻键（link，缺省用 title），刷新列表后不会错位到其他文章。
    expanded_news: Option<String>,
    autostart: bool,
    drag_origin: Option<(i32, i32, i32, i32)>,
}

impl WidgetApp {
    pub fn new(ctx: Context, runtime: Arc<Runtime>) -> Self {
        install_chinese_font(&ctx);
        let tray = tray::build(ctx.clone());
        let settings = runtime.settings_snapshot();
        let now = chrono::Local::now();
        let province = cities::province_of(&settings.city);
        Self {
            runtime,
            tray,
            tab: Tab::Weather,
            settings_open: false,
            first_frame: true,
            view: ViewMode::Hourly,
            province,
            search_text: String::new(),
            expanded_search: false,
            new_rss: String::new(),
            rss_error: String::new(),
            new_time: "08:00".into(),
            new_cycle: "daily".into(),
            reminder_error: String::new(),
            time_draft: None,
            calendar_year: now.year(),
            calendar_month: now.month(),
            selected_iso: None,
            expanded_news: None,
            autostart: auto_launch_enabled(),
            drag_origin: None,
        }
    }

    fn mutate<F: FnOnce(&mut AppSettings)>(&self, f: F) {
        {
            let mut settings = self.runtime.settings.lock().unwrap();
            f(&mut settings);
        }
        self.runtime.save_settings();
    }

    fn apply_city(&mut self, city: String) {
        if city.is_empty() {
            return;
        }
        self.mutate(|s| s.city = city.clone());
        self.province = cities::province_of(&city);
        self.runtime.refresh_weather(city);
    }

    /// 跨年翻月：delta=-1 上个月，+1 下个月。
    fn shift_calendar_month(&mut self, delta: i32) {
        let total = self.calendar_year * 12 + (self.calendar_month as i32 - 1) + delta;
        self.calendar_year = total.div_euclid(12);
        self.calendar_month = (total.rem_euclid(12) + 1) as u32;
        self.selected_iso = None;
    }

    fn process_tray(&mut self, ctx: &Context) {
        let cmd = {
            let mut guard = self.tray.commands.lock().unwrap();
            std::mem::take(&mut *guard)
        };
        if cmd.show {
            self.runtime.show_window();
            window::show_main();
        }
        if cmd.refresh_weather {
            let city = self.runtime.settings_snapshot().city;
            self.runtime.refresh_weather(city);
        }
        if cmd.refresh_news {
            self.runtime.refresh_news();
        }
        if cmd.open_settings {
            self.settings_open = true;
        }
        if cmd.quit {
            window::save_current_position();
            std::process::exit(0);
        }
        let _ = ctx;
    }

    fn active_festival(&self) -> Option<crate::calendar::FestivalDef> {
        let shared = self.runtime.shared.lock().unwrap();
        let cfg = self.runtime.settings.lock().unwrap();
        if cfg.festival_skin_enabled {
            shared.festival
        } else {
            None
        }
    }

    fn snapshot(&self) -> WeatherDataCache {
        let shared = self.runtime.shared.lock().unwrap();
        let cfg = self.runtime.settings.lock().unwrap();
        WeatherDataCache {
            weather: shared.weather.clone(),
            weather_error: shared.weather_error.clone(),
            loading_weather: shared.loading_weather,
            news: shared.news.clone(),
            news_error: shared.news_error.clone(),
            loading_news: shared.loading_news,
            theme: shared.theme,
            festival: if cfg.festival_skin_enabled { shared.festival } else { None },
            scheme: cfg.color_scheme.clone(),
        }
    }
}

#[derive(Default)]
struct WeatherDataCache {
    weather: Option<WeatherData>,
    weather_error: String,
    loading_weather: bool,
    news: Arc<Vec<NewsItem>>,
    news_error: String,
    loading_news: bool,
    theme: WeatherTheme,
    festival: Option<crate::calendar::FestivalDef>,
    scheme: String,
}

impl eframe::App for WidgetApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.process_tray(ctx);
        if self.first_frame {
            self.first_frame = false;
            self.runtime.show_window();
            window::show_main();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let cache = self.snapshot();
        let tokens = theme::theme_tokens(cache.theme, &cache.scheme, cache.festival.map(|f| f.key));
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.style_mut_of(theme, |style| apply_tokens(style, &tokens));
        }
        let bg = blend(tokens.bg_top, tokens.bg_bottom, 0.35);

        let frame = Frame::new()
            .fill(bg)
            .inner_margin(Margin::same(0))
            .stroke(egui::Stroke::new(1.0_f32, tokens.stroke));
        frame.show(ui, |ui| {
            // 顶部拖拽条：整窗空白处可拖动，不遮挡按钮。
            let drag = ui.allocate_exact_size(Vec2::new(ui.available_width().max(1.0), 10.0), Sense::drag()).1;
            if drag.drag_started() {
                self.drag_origin = window::cursor_pos().zip(window::window_pos())
                    .map(|((cx, cy), (wx, wy))| (cx, cy, wx, wy));
            }
            if drag.dragged() {
                if let (Some((cx0, cy0, wx0, wy0)), Some((cx, cy))) = (self.drag_origin, window::cursor_pos()) {
                    window::move_to(wx0 + cx - cx0, wy0 + cy - cy0);
                }
            }
            if drag.drag_stopped() {
                self.drag_origin = None;
                window::save_current_position();
            }

            let glass = Frame::new()
                .fill(tokens.surface)
                .inner_margin(Margin::same(6))
                .corner_radius(14.0)
                .stroke(egui::Stroke::new(1.0_f32, tokens.stroke));

            glass.show(ui, |ui| {
                ui.vertical(|ui| {
                    self.header(ui, &tokens);
                    ui.separator();
                    ui.vertical(|ui| match self.tab {
                        Tab::Weather => self.weather_panel(ui, &cache, &tokens),
                        Tab::Calendar => self.calendar_panel(ui, &tokens),
                        Tab::News => self.news_panel(ui, &cache, &tokens),
                    });
                });
            });

            if self.settings_open {
                // 遮罩隔离背景内容，保证设置弹层文字对比度（skill: scrim legibility）。
                // 320×335 的窗口里背景只有日历/天气，遮罩需足够强才能压住底层文字。
                ui.painter().rect_filled(ui.max_rect(), 0.0_f32, Color32::from_black_alpha(150));
                self.settings_window(&ctx, &tokens);
            }
        });
    }
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let ar = a.r() as f32;
    let ag = a.g() as f32;
    let ab = a.b() as f32;
    let br = b.r() as f32;
    let bg = b.g() as f32;
    let bb = b.b() as f32;
    Color32::from_rgb(
        (ar + (br - ar) * t) as u8,
        (ag + (bg - ag) * t) as u8,
        (ab + (bb - ab) * t) as u8,
    )
}

fn apply_tokens(style: &mut egui::Style, tokens: &ThemeTokens) {
    let apply = |w: &mut egui::style::WidgetVisuals| {
        w.fg_stroke.color = tokens.text;
        w.bg_stroke.color = tokens.stroke;
        w.bg_fill = tokens.surface;
        w.weak_bg_fill = if tokens.is_dark {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_white_alpha(40)
        };
    };
    apply(&mut style.visuals.widgets.noninteractive);
    apply(&mut style.visuals.widgets.inactive);
    apply(&mut style.visuals.widgets.hovered);
    apply(&mut style.visuals.widgets.active);
    apply(&mut style.visuals.widgets.open);
    style.visuals.window_fill = tokens.window_fill;
    style.visuals.window_stroke.color = tokens.stroke;
    style.visuals.extreme_bg_color = tokens.surface;
    // 所有可点击控件悬停时显示手形光标（Button 及基于 Button 的 selectable_label）。
    // ComboBox / Checkbox / CollapsingHeader 不走 Button，已在各自调用处显式设置。
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
}

/// 给非 Button 的可点击控件补上手形光标，保持全应用一致。
trait HandCursor {
    fn hand(self) -> Self;
}
impl HandCursor for egui::Response {
    fn hand(self) -> Self {
        self.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

fn danger(tokens: &ThemeTokens) -> Color32 {
    if tokens.is_dark {
        Color32::from_rgb(252, 165, 165)
    } else {
        Color32::from_rgb(185, 28, 28)
    }
}

fn soft(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// 用 egui 的矢量绘制天气图标，避免字体/emoji 差异。
fn weather_icon(ui: &mut egui::Ui, code: i64, size: f32, tokens: &ThemeTokens) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let ink = tokens.accent;
    let cloud = tokens.text_muted;
    let stroke = egui::Stroke::new((size * 0.055).max(1.0), ink);
    let at = |dx: f32, dy: f32| egui::pos2(c.x + dx * size, c.y + dy * size);

    let draw_cloud = |p: &egui::Painter, dy: f32| {
        p.circle_filled(at(-0.18, dy + 0.05), size * 0.16, cloud);
        p.circle_filled(at(0.0, dy - 0.02), size * 0.22, cloud);
        p.circle_filled(at(0.20, dy + 0.05), size * 0.16, cloud);
        p.rect_filled(
            egui::Rect::from_min_max(at(-0.34, dy + 0.05), at(0.34, dy + 0.20)),
            4.0,
            cloud,
        );
    };

    match code {
        0 => {
            p.circle_filled(c, size * 0.17, ink);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sx, sy) = (a.cos(), a.sin());
                p.line_segment([at(sx * 0.30, sy * 0.30), at(sx * 0.44, sy * 0.44)], stroke);
            }
        }
        1 | 2 => {
            p.circle_filled(at(0.20, -0.22), size * 0.13, ink);
            draw_cloud(p, 0.06);
        }
        3 => draw_cloud(p, 0.0),
        45 | 48 => {
            draw_cloud(p, -0.10);
            for dy in [0.18, 0.30] {
                p.line_segment([at(-0.28, dy), at(0.28, dy)], stroke);
            }
        }
        51 | 53 | 55 | 61 | 63 | 65 | 80 | 81 | 82 => {
            draw_cloud(p, -0.12);
            for dx in [-0.20, 0.0, 0.20] {
                p.line_segment([at(dx, 0.18), at(dx - 0.06, 0.38)], stroke);
            }
        }
        71 | 73 | 75 | 77 | 85 | 86 => {
            draw_cloud(p, -0.12);
            for (dx, dy) in [(-0.20, 0.22), (0.0, 0.32), (0.20, 0.22)] {
                p.line_segment([at(dx - 0.05, dy), at(dx + 0.05, dy)], stroke);
                p.line_segment([at(dx, dy - 0.05), at(dx, dy + 0.05)], stroke);
            }
        }
        95 | 96 | 99 => {
            draw_cloud(p, -0.16);
            p.add(egui::epaint::Shape::line(
                vec![at(0.04, 0.10), at(-0.10, 0.28), at(0.04, 0.28), at(-0.06, 0.46)],
                stroke,
            ));
        }
        _ => {
            p.circle_filled(c, size * 0.20, ink);
            p.circle_filled(at(0.18, -0.16), size * 0.18, blend(tokens.bg_top, tokens.bg_bottom, 0.35));
        }
    }
}

fn install_chinese_font(ctx: &Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhl.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    let bytes = candidates.iter().find_map(|p| std::fs::read(p).ok());
    if let Some(bytes) = bytes {
        let mut fonts = FontDefinitions::empty();
        fonts.font_data.insert("cjk".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "cjk".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "cjk".to_owned());
        ctx.set_fonts(fonts);
    }
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.text_styles.insert(
                TextStyle::Small,
                egui::FontId::new(10.5, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Body,
                egui::FontId::new(12.0, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Button,
                egui::FontId::new(12.0, FontFamily::Proportional),
            );
            style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(40, 48, 60);
            style.visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(40, 48, 60);
        });
    }
}

fn auto_launch_enabled() -> bool {
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name("mywether-pure-rust")
        .set_app_path(std::env::current_exe().unwrap_or_default().to_string_lossy().as_ref())
        .build()
        .map(|a| a.is_enabled().unwrap_or(false))
        .unwrap_or(false)
}

impl WidgetApp {
    fn header(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        let accent = tokens.accent;
        let festival = self.active_festival();
        ui.horizontal(|ui| {
            let tabs = [("天气", Tab::Weather), ("日历", Tab::Calendar), ("新闻", Tab::News)];
            for (label, tab) in tabs {
                let active = self.tab == tab;
                let text = RichText::new(label).color(if active { accent } else { tokens.text_muted });
                let fill = if active { soft(accent, if tokens.is_dark { 46 } else { 30 }) } else { Color32::TRANSPARENT };
                if ui.add(egui::Button::new(text).fill(fill).min_size(Vec2::new(56.0, 24.0))).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("×").clicked() {
                    window::save_current_position();
                    self.runtime.hide_window();
                }
                if ui.button("设置").clicked() {
                    self.settings_open = true;
                }
                // 节日徽标放进右侧布局，避免固定留白 + 徽标把按钮挤出窗口。
                if let Some(f) = festival {
                    ui.label(RichText::new(f.badge).size(10.0).color(accent));
                }
            });
        });
    }

    fn weather_panel(&mut self, ui: &mut egui::Ui, cache: &WeatherDataCache, tokens: &ThemeTokens) {
        let accent = tokens.accent;
        self.city_row(ui, tokens);

        let Some(w) = cache.weather.as_ref() else {
            ui.centered_and_justified(|ui| {
                if cache.loading_weather {
                    ui.label("天气加载中…");
                } else if !cache.weather_error.is_empty() {
                    ui.label(
                        RichText::new(format!("天气获取失败：{}", cache.weather_error))
                            .size(11.0)
                            .color(danger(tokens)),
                    );
                } else {
                    ui.label("暂无天气数据");
                }
            });
            return;
        };

        ui.horizontal(|ui| {
            let (desc, _icon) = theme::describe(w.current.weather_code, !w.current.is_day || theme::is_night_now());
            ui.label(RichText::new(format!("{:.0}°", w.current.temperature)).size(34.0).color(accent));
            weather_icon(ui, w.current.weather_code, 26.0, tokens);
            ui.vertical(|ui| {
                ui.label(RichText::new(desc).size(14.0));
                ui.label(RichText::new(format!("{} · 更新 {}", w.city, w.updated_at)).size(10.0).color(tokens.text_muted));
            });
        });
        if !cache.weather_error.is_empty() {
            ui.label(RichText::new(format!("（缓存）{}", cache.weather_error)).size(10.0).color(danger(tokens)));
        }

        ui.add_space(4.0);
        egui::Grid::new("metrics").num_columns(4).spacing([4.0, 2.0]).show(ui, |ui| {
            let cells = [
                ("湿度", format!("{:.0}%", w.current.humidity)),
                ("风向", weather::wind_dir_text(w.current.wind_direction)),
                ("风力", format!("{}级", weather::wind_level(w.current.wind_speed))),
                ("体感", format!("{}°", weather::feels_like(w.current.temperature, w.current.humidity, w.current.wind_speed))),
            ];
            for (label, value) in cells {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(label).size(10.0).color(tokens.text_muted));
                    ui.label(RichText::new(value).size(12.0));
                });
            }
            ui.end_row();
        });

        ui.add_space(6.0);
        // 分段控件：选中项用强调色填充，与顶部标签页一致，避免选中态含糊（skill: state parity）。
        ui.horizontal(|ui| {
            for (label, view) in [("逐时", ViewMode::Hourly), ("未来7天", ViewMode::Daily)] {
                let active = self.view == view;
                let fill = if active {
                    soft(accent, if tokens.is_dark { 46 } else { 30 })
                } else {
                    Color32::TRANSPARENT
                };
                let text = RichText::new(label)
                    .size(11.0)
                    .color(if active { accent } else { tokens.text_muted });
                if ui
                    .add(egui::Button::new(text).fill(fill).min_size(Vec2::new(58.0, 22.0)))
                    .clicked()
                {
                    self.view = view;
                }
            }
            // 拖动提示：与旧版一致，提示用户按住预报条可直接拖动查看（skill: affordance）。
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("按住拖动").size(9.0).color(tokens.text_muted));
            });
        });

        let cards: Vec<(String, i64, String, String)> = match self.view {
            ViewMode::Hourly => w
                .hourly
                .iter()
                .map(|h| {
                    let label = h.time.get(11..16).unwrap_or(&h.time).to_string();
                    let _icon = theme::describe(h.weather_code, false).1;
                    (label, h.weather_code, format!("{:.0}°", h.temperature), format!("{}%", h.precipitation_probability))
                })
                .collect(),
            ViewMode::Daily => w
                .daily
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let label = if i == 0 { "今天".into() } else if i == 1 { "明天".into() } else { d.date.get(5..).unwrap_or(&d.date).to_string() };
                    let _icon = theme::describe(d.weather_code, false).1;
                    (label, d.weather_code, format!("{:.0}/{:.0}", d.temp_max, d.temp_min), format!("{}%", d.precipitation_probability))
                })
                .collect(),
        };

        // 预报条：统一卡片尺寸与间距，降水概率单独一行并加前缀，避免「0% 晴」歧义。
        // 拖动即可横向滚动（无需拖滚动条），隐藏滚动条并支持松手惯性 —— 与旧版交互一致。
        ui.spacing_mut().item_spacing.x = 6.0;
        let drag_scroll = ScrollSource {
            scroll_bar: false,
            drag: DragScroll::Always,
            mouse_wheel: true,
        };
        ScrollArea::horizontal()
            .id_salt("forecast")
            .scroll_source(drag_scroll)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_drag_cursor(egui::CursorIcon::Grabbing)
            .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (label, code, value, pop) in cards {
                    ui.allocate_ui_with_layout(
                        Vec2::new(60.0, 72.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            let card = Frame::new()
                                .fill(soft(tokens.text, if tokens.is_dark { 12 } else { 8 }))
                                .inner_margin(Margin::symmetric(4, 4))
                                .corner_radius(8.0)
                                .stroke(egui::Stroke::new(1.0, soft(tokens.stroke, 110)));
                            card.show(ui, |ui| {
                                ui.set_width(50.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(RichText::new(label).size(10.0).color(tokens.text_muted));
                                    weather_icon(ui, code, 18.0, tokens);
                                    ui.label(RichText::new(value).size(12.0).strong().color(accent));
                                    ui.label(RichText::new(format!("降水{}", pop)).size(9.0).color(tokens.text_muted));
                                });
                            });
                        },
                    );
                }
            });
        });
    }

    fn city_row(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        ui.horizontal(|ui| {
            let settings = self.runtime.settings_snapshot();
            egui::ComboBox::from_id_salt("province")
                .selected_text(&self.province)
                .width(88.0)
                .show_ui(ui, |ui| {
                    for p in cities::provinces() {
                        if ui.selectable_label(self.province == *p, p).clicked() {
                            self.province = p.clone();
                            if let Some(city) = cities::cities_of(p).first() {
                                let city = city.clone();
                                self.apply_city(city);
                            }
                        }
                    }
                })
                .response.hand();
            let mut city = settings.city.clone();
            egui::ComboBox::from_id_salt("city")
                .selected_text(city.clone())
                .width(92.0)
                .show_ui(ui, |ui| {
                    for c in cities::cities_of(&self.province) {
                        if ui.selectable_label(settings.city == *c, c).clicked() {
                            city = c.clone();
                            self.apply_city(city.clone());
                        }
                    }
                })
                .response.hand();
            if ui.button("搜索").clicked() {
                self.expanded_search = !self.expanded_search;
            }
            if ui.button("刷新").clicked() {
                let c = self.runtime.settings_snapshot().city;
                self.runtime.refresh_weather(c);
            }
        });
        if self.expanded_search {
            ui.add(egui::TextEdit::singleline(&mut self.search_text).hint_text("输入城市名 / 拼音首字母"));
            if !self.search_text.trim().is_empty() {
                let hits = cities::search(&self.search_text);
                if hits.is_empty() {
                    ui.label(RichText::new("未找到城市").size(10.0).color(tokens.text_muted));
                } else {
                    ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                        for hit in hits {
                            let label = format!("{} · {}", hit.name, hit.province);
                            if ui.button(label).clicked() {
                                let name = hit.name.clone();
                                self.search_text.clear();
                                self.expanded_search = false;
                                self.apply_city(name);
                            }
                        }
                    });
                }
            }
        }
    }

    fn calendar_panel(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        let accent = tokens.accent;
        // 与旧版一致的头部：◀ / 年下拉 / 月下拉 / 今 / ▶。
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if ui.add_sized([26.0, 24.0], egui::Button::new("◀")).clicked() {
                self.shift_calendar_month(-1);
            }
            let now_year = chrono::Local::now().year();
            egui::ComboBox::from_id_salt("cal-year")
                .selected_text(format!("{}年", self.calendar_year))
                .width(70.0)
                .show_ui(ui, |ui| {
                    for y in (now_year - 10)..=(now_year + 10) {
                        if ui.selectable_label(self.calendar_year == y, format!("{}年", y)).clicked() {
                            self.calendar_year = y;
                            self.selected_iso = None;
                        }
                    }
                })
                .response.hand();
            egui::ComboBox::from_id_salt("cal-month")
                .selected_text(format!("{}月", self.calendar_month))
                .width(54.0)
                .show_ui(ui, |ui| {
                    for m in 1..=12 {
                        if ui.selectable_label(self.calendar_month == m, format!("{}月", m)).clicked() {
                            self.calendar_month = m;
                            self.selected_iso = None;
                        }
                    }
                })
                .response.hand();
            if ui
                .add_sized(
                    [26.0, 24.0],
                    egui::Button::new(RichText::new("今").color(accent).strong()),
                )
                .clicked()
            {
                let now = chrono::Local::now();
                self.calendar_year = now.year();
                self.calendar_month = now.month();
                self.selected_iso = None;
            }
            if ui.add_sized([26.0, 24.0], egui::Button::new("▶")).clicked() {
                self.shift_calendar_month(1);
            }
        });

        let settings = self.runtime.settings_snapshot();
        let weekdays: [&str; 7] = if settings.show_week_label {
            ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
        } else {
            ["日", "一", "二", "三", "四", "五", "六"]
        };
        // 星期标题与日期格必须共用同一列宽、同一零间距、同一左内边距，否则列会错位。
        let grid_pad = 8.0;
        let cell_w = ((ui.available_width() - grid_pad * 2.0) / 7.0).max(34.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(grid_pad);
            for w in weekdays {
                ui.add_sized(
                    [cell_w, 14.0],
                    egui::Label::new(RichText::new(w).size(10.0).color(tokens.text_muted))
                        .halign(egui::Align::Center),
                );
            }
        });

        let cells = calendar::month_cells(self.calendar_year, self.calendar_month);
        for chunk in cells.chunks(7) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(grid_pad);
                for cell in chunk {
                    self.calendar_cell(ui, cell, tokens, settings.show_lunar, cell_w);
                }
            });
        }
        // 底部：今天农历 + 节气；图例用彩色圆点标出今天/法定假日/调休上班（与旧版一致）。
        ui.add_space(6.0);
        let (lunar, term) = calendar::today_lunar();
        let lunar_text = if term.is_empty() {
            format!("农历{}", lunar)
        } else {
            format!("农历{} · {}", lunar, term)
        };
        ui.label(RichText::new(lunar_text).size(10.5).color(tokens.text_muted));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let legend = [
                (accent, "今天"),
                (Color32::from_rgb(224, 82, 82), "法定假日"),
                (tokens.text_muted, "调休上班"),
            ];
            for (i, (color, label)) in legend.iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.0);
                }
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, *color);
                ui.label(RichText::new(*label).size(10.0).color(tokens.text_muted));
            }
        });
        if let Some(iso) = &self.selected_iso {
            ui.label(RichText::new(format!("已选 {}", iso)).size(9.0).color(tokens.text_muted));
        }
    }

    fn calendar_cell(&mut self, ui: &mut egui::Ui, cell: &DayCell, tokens: &ThemeTokens, show_lunar: bool, cell_w: f32) {
        let accent = tokens.accent;
        let color = if cell.is_holiday {
            Color32::from_rgb(200, 60, 60)
        } else if cell.is_makeup_workday {
            tokens.text_muted
        } else if cell.is_current_month {
            tokens.text
        } else {
            tokens.text_muted
        };
        let second = if show_lunar { cell.lunar_text.clone() } else { String::new() };
        let marker = if cell.is_holiday { "休" } else if cell.is_makeup_workday { "班" } else { "" };
        let text = if second.is_empty() {
            format!("{}{}", cell.day, marker)
        } else {
            format!("{}\n{}{}", cell.day, second, marker)
        };
        let mut text = RichText::new(text).size(10.5).color(color);
        if cell.is_today {
            text = text.color(accent).strong();
        }
        // 今日：填充强调色的胶囊底，而不只是描边，缩略图里也能一眼定位（skill: active state parity）。
        let fill = if cell.is_today {
            soft(accent, if tokens.is_dark { 74 } else { 52 })
        } else {
            Color32::TRANSPARENT
        };
        let resp = ui.add_sized(
            [cell_w, 26.0],
            egui::Button::new(text).fill(fill).frame(cell.is_today),
        );
        if resp.clicked() {
            self.selected_iso = Some(cell.iso.clone());
            if !cell.is_current_month {
                if let Ok(date) = chrono::NaiveDate::parse_from_str(&cell.iso, "%Y-%m-%d") {
                    self.calendar_year = date.year();
                    self.calendar_month = date.month();
                }
            }
        }
    }

    fn news_panel(&mut self, ui: &mut egui::Ui, cache: &WeatherDataCache, tokens: &ThemeTokens) {
        let accent = tokens.accent;
        if cache.loading_news {
            ui.label(RichText::new("新闻加载中…").size(11.0).color(tokens.text_muted));
        }
        if !cache.news_error.is_empty() {
            ui.label(RichText::new(&cache.news_error).size(10.0).color(danger(tokens)));
        }
        if cache.news.is_empty() {
            if !cache.loading_news && cache.news_error.is_empty() {
                let has_feeds = {
                    let cfg = self.runtime.settings_snapshot();
                    !cfg.rss_feeds.is_empty() || cfg.fixed_sources.iter().any(|s| s.on)
                };
                let hint = if has_feeds { "暂无新闻" } else { "暂无新闻，可在设置中添加 RSS 源" };
                ui.label(RichText::new(hint).size(11.0).color(tokens.text_muted));
            }
            return;
        }
        ui.spacing_mut().item_spacing.y = 5.0;
        ScrollArea::vertical().id_salt("news").show(ui, |ui| {
            for item in cache.news.iter() {
                // 用文章链接（缺省用标题）作为展开键，刷新列表后不会错位到别的文章。
                let key = if item.link.is_empty() { item.title.clone() } else { item.link.clone() };
                let expanded = self.expanded_news.as_deref() == Some(key.as_str());
                // 每条新闻用独立卡片承载，标题自动换行，时间/展开提示单独成行，
                // 避免长标题与时间标签在同一行互相挤压（skill: line-height / contrast）。
                let card = Frame::new()
                    .fill(if expanded {
                        soft(accent, if tokens.is_dark { 34 } else { 22 })
                    } else {
                        soft(tokens.text, if tokens.is_dark { 12 } else { 8 })
                    })
                    .inner_margin(Margin::symmetric(8, 6))
                    .corner_radius(8.0)
                    .stroke(egui::Stroke::new(1.0, soft(tokens.stroke, 110)));
                card.show(ui, |ui| {
                    ui.vertical(|ui| {
                        let title = if expanded {
                            RichText::new(&item.title).color(accent).size(12.0).strong()
                        } else {
                            RichText::new(&item.title).size(12.0).color(tokens.text)
                        };
                        if ui.add(egui::Button::new(title).wrap().frame(false)).clicked() {
                            self.expanded_news = if expanded { None } else { Some(key.clone()) };
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&item.time).size(9.5).color(tokens.text_muted));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(if expanded { "收起" } else { "详情" })
                                        .size(9.5)
                                        .color(tokens.text_muted),
                                );
                            });
                        });
                        if expanded && !item.summary.is_empty() {
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&item.summary)
                                        .size(10.5)
                                        .color(tokens.text_muted)
                                        .weak(),
                                )
                                .wrap(),
                            );
                        }
                        if expanded
                            && !item.link.is_empty()
                            && ui.button("打开原文").clicked()
                            && (item.link.starts_with("http://") || item.link.starts_with("https://"))
                        {
                            let _ = open::that(&item.link);
                        }
                    });
                });
            }
        });
    }

    fn settings_window(&mut self, ctx: &Context, tokens: &ThemeTokens) {
        let mut open = self.settings_open;
        let modal_frame = Frame::new()
            .fill(tokens.window_fill)
            .inner_margin(Margin::symmetric(12, 10))
            .corner_radius(14.0)
            .stroke(egui::Stroke::new(1.0, tokens.stroke));
        egui::Window::new("设置")
            .collapsible(false)
            .resizable(false)
            .fixed_size([300.0, 296.0])
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_frame)
            .open(&mut open)
            .show(ctx, |ui| {
                // 给底部「完成」按钮预留高度，避免滚动区占满固定窗口把按钮顶出裁剪区。
                let scroll_h = (ui.available_height() - 34.0).clamp(80.0, 210.0);
                ScrollArea::vertical()
                    .id_salt("settings")
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        self.settings_body(ui, tokens);
                    });
                ui.separator();
                if ui.button("完成").clicked() {
                    self.settings_open = false;
                }
            });
        if !open {
            self.settings_open = false;
        }
        if !self.settings_open {
            self.time_draft = None;
        }
    }

    fn settings_body(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        let collapsing = ui.collapsing("城市与外观", |ui| {
            let settings = self.runtime.settings_snapshot();
            egui::ComboBox::from_label("省份")
                .selected_text(&self.province)
                .show_ui(ui, |ui| {
                    for p in cities::provinces() {
                        if ui.selectable_label(self.province == *p, p).clicked() {
                            self.province = p.clone();
                            if let Some(city) = cities::cities_of(p).first() {
                                let city = city.clone();
                                self.apply_city(city);
                            }
                        }
                    }
                })
                .response.hand();
            let city = settings.city.clone();
            egui::ComboBox::from_label("城市")
                .selected_text(&city)
                .show_ui(ui, |ui| {
                    for c in cities::cities_of(&self.province) {
                        if ui.selectable_label(settings.city == *c, c).clicked() {
                            let name = c.clone();
                            self.apply_city(name);
                        }
                    }
                })
                .response.hand();
            let mut scheme = settings.color_scheme.clone();
            let schemes = [("auto", "自动"), ("blue", "蓝色"), ("green", "绿色"), ("orange", "橙色"), ("gray", "灰色")];
            egui::ComboBox::from_label("配色")
                .selected_text(schemes.iter().find(|(k, _)| *k == scheme).map(|(_, n)| *n).unwrap_or("自动"))
                .show_ui(ui, |ui| {
                    for (k, n) in schemes {
                        if ui.selectable_label(scheme == k, n).clicked() {
                            scheme = k.to_string();
                            self.mutate(|s| s.color_scheme = scheme.clone());
                        }
                    }
                })
                .response.hand();
            let mut lunar = settings.show_lunar;
            let mut week = settings.show_week_label;
            let mut festival = settings.festival_skin_enabled;
            if ui.checkbox(&mut lunar, "日历显示农历").hand().changed() {
                self.mutate(|s| s.show_lunar = lunar);
            }
            if ui.checkbox(&mut week, "日期显示「周日」").hand().changed() {
                self.mutate(|s| s.show_week_label = week);
            }
            if ui.checkbox(&mut festival, "节日皮肤").hand().changed() {
                self.mutate(|s| s.festival_skin_enabled = festival);
            }
        });
        collapsing.header_response.hand();

        let collapsing = ui.collapsing("天气提醒", |ui| {
            let settings = self.runtime.settings_snapshot();
            if matches!(&self.time_draft, Some((idx, _)) if *idx >= settings.time_reminders.len()) {
                self.time_draft = None;
            }
            let mut rain = settings.reminders.rain;
            let mut snow = settings.reminders.snow;
            let mut drop = settings.reminders.temp_drop;
            let mut severe = settings.reminders.severe;
            if ui.checkbox(&mut rain, "降水带伞").hand().changed() {
                self.mutate(|s| s.reminders.rain = rain);
            }
            if ui.checkbox(&mut snow, "下雪保暖").hand().changed() {
                self.mutate(|s| s.reminders.snow = snow);
            }
            if ui.checkbox(&mut drop, "降温提醒").hand().changed() {
                self.mutate(|s| s.reminders.temp_drop = drop);
            }
            if ui.checkbox(&mut severe, "恶劣天气").hand().changed() {
                self.mutate(|s| s.reminders.severe = severe);
            }
            ui.separator();
            for i in 0..settings.time_reminders.len() {
                let r = settings.time_reminders[i].clone();
                ui.horizontal(|ui| {
                    // 草稿模式：聚焦后只修改草稿，失焦时才校验并提交，避免输入中间态被逐帧回退。
                    let editing = matches!(&self.time_draft, Some((idx, _)) if *idx == i);
                    let mut buf = if editing {
                        self.time_draft.as_ref().map(|(_, s)| s.clone()).unwrap_or_else(|| r.time.clone())
                    } else {
                        r.time.clone()
                    };
                    let resp = ui.add_sized([50.0, 20.0], egui::TextEdit::singleline(&mut buf));
                    if resp.has_focus() {
                        self.time_draft = Some((i, buf));
                    } else if resp.lost_focus() {
                        match crate::config::validate_reminder(&buf, &r.cycle) {
                            Ok(t) => {
                                // 同一帧里可能刚删除了前面的行，提交前确认索引仍有效。
                                let still_there = self
                                    .runtime
                                    .settings
                                    .lock()
                                    .map(|s| i < s.time_reminders.len())
                                    .unwrap_or(false);
                                if still_there && t != r.time {
                                    self.mutate(|s| s.time_reminders[i].time = t);
                                }
                                self.reminder_error.clear();
                            }
                            Err(e) => self.reminder_error = e,
                        }
                        if matches!(&self.time_draft, Some((idx, _)) if *idx == i) {
                            self.time_draft = None;
                        }
                    }
                    ui.label(RichText::new(ReminderCycle::label(&r.cycle)).size(10.0));
                    let mut on = r.on;
                    if ui.checkbox(&mut on, "").hand().changed() {
                        let idx = i;
                        self.mutate(|s| s.time_reminders[idx].on = on);
                    }
                    let mut summary = r.summary;
                    if ui.checkbox(&mut summary, "详情").hand().changed() {
                        let idx = i;
                        self.mutate(|s| s.time_reminders[idx].summary = summary);
                    }
                    if ui.button("删除").clicked() {
                        let idx = i;
                        self.mutate(|s| { s.time_reminders.remove(idx); });
                        self.time_draft = match self.time_draft.take() {
                            Some((di, _)) if di == i => None,
                            Some((di, draft)) if di > i => Some((di - 1, draft)),
                            other => other,
                        };
                        self.reminder_error.clear();
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add_sized([50.0, 20.0], egui::TextEdit::singleline(&mut self.new_time).hint_text("HH:MM"));
                let cycles = [
                    ("daily", "每天"), ("workday", "工作日"), ("weekly:1", "每周一"), ("weekly:2", "每周二"),
                    ("weekly:3", "每周三"), ("weekly:4", "每周四"), ("weekly:5", "每周五"), ("weekly:6", "每周六"),
                    ("weekly:7", "每周日"), ("every:1", "每1小时"), ("every:2", "每2小时"), ("every:3", "每3小时"),
                    ("every:4", "每4小时"), ("every:6", "每6小时"), ("every:8", "每8小时"), ("every:12", "每12小时"),
                ];
                let label = ReminderCycle::label(&self.new_cycle);
                egui::ComboBox::from_id_salt("new-cycle").selected_text(label).show_ui(ui, |ui| {
                    for (k, n) in cycles {
                        if ui.selectable_label(self.new_cycle == k, n).clicked() {
                            self.new_cycle = k.to_string();
                        }
                    }
                }).response.hand();
                if ui.button("添加").clicked() {
                    let settings = self.runtime.settings_snapshot();
                    match crate::config::validate_reminder(&self.new_time, &self.new_cycle) {
                        Ok(time) => {
                            if settings.time_reminders.len() >= crate::config::REMINDER_MAX {
                                self.reminder_error = format!("最多添加 {} 条时间提醒", crate::config::REMINDER_MAX);
                            } else if settings.time_reminders.iter().any(|r| r.time == time && r.cycle == self.new_cycle) {
                                self.reminder_error = "该时间和周期的提醒已存在".into();
                            } else {
                                let cycle = self.new_cycle.clone();
                                self.mutate(|s| s.time_reminders.push(crate::config::TimeReminder {
                                    time, summary: false, on: true, cycle,
                                }));
                                self.reminder_error.clear();
                            }
                        }
                        Err(e) => self.reminder_error = e,
                    }
                }
            });
            if !self.reminder_error.is_empty() {
                ui.label(RichText::new(&self.reminder_error).size(10.0).color(danger(tokens)));
            }
        });
        collapsing.header_response.hand();

        let collapsing = ui.collapsing("新闻源", |ui| {
            let settings = self.runtime.settings_snapshot();
            for (i, url) in settings.rss_feeds.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(url).size(10.0));
                    if ui.button("×").clicked() {
                        let idx = i;
                        self.mutate(|s| { s.rss_feeds.remove(idx); });
                        self.runtime.refresh_news();
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add_sized([170.0, 20.0], egui::TextEdit::singleline(&mut self.new_rss).hint_text("https://..."));
                if ui.button("添加").clicked() {
                    let cfg = self.runtime.settings_snapshot();
                    match crate::config::validate_rss(&cfg, &self.new_rss) {
                        Ok(url) => {
                            self.mutate(|s| s.rss_feeds.push(url));
                            self.new_rss.clear();
                            self.rss_error.clear();
                            self.runtime.refresh_news();
                        }
                        Err(e) => self.rss_error = e,
                    }
                }
            });
            ui.label(RichText::new(format!("自定义 RSS {}/{}", settings.rss_feeds.len(), RSS_MAX)).size(10.0).color(tokens.text_muted));
            if !self.rss_error.is_empty() {
                ui.label(RichText::new(&self.rss_error).size(10.0).color(danger(tokens)));
            }
            ui.separator();
            for i in 0..settings.fixed_sources.len() {
                let name = settings.fixed_sources[i].name.clone();
                let mut on = settings.fixed_sources[i].on;
                if ui.checkbox(&mut on, name).hand().changed() {
                    let idx = i;
                    self.mutate(|s| s.fixed_sources[idx].on = on);
                    self.runtime.refresh_news();
                }
            }
        });
        collapsing.header_response.hand();

        let collapsing = ui.collapsing("系统", |ui| {
            let mut autostart = self.autostart;
            if ui.checkbox(&mut autostart, "开机自启").hand().changed() {
                if let Ok(app) = auto_launch::AutoLaunchBuilder::new()
                    .set_app_name("mywether-pure-rust")
                    .set_app_path(std::env::current_exe().unwrap_or_default().to_string_lossy().as_ref())
                    .build()
                {
                    let _ = if autostart { app.enable() } else { app.disable() };
                    self.autostart = autostart;
                }
            }
            if ui.button("立即刷新天气").clicked() {
                let city = self.runtime.settings_snapshot().city;
                self.runtime.refresh_weather(city);
            }
        });
        collapsing.header_response.hand();
    }
}
