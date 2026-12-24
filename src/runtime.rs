//! 后台运行时：天气 / 新闻请求、30 分钟刷新、提醒定时器。
//! UI 帧循环只读取共享状态，不直接发网络请求。

use crate::calendar::{self, FestivalDef};
use crate::config::{self, AppSettings};
use crate::news::{self, NewsItem};
use crate::reminders;
use crate::theme::{self, WeatherTheme};
use crate::weather::WeatherData;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct Shared {
    pub weather: Option<WeatherData>,
    pub weather_error: String,
    pub loading_weather: bool,
    pub news: Arc<Vec<NewsItem>>,
    pub news_error: String,
    pub loading_news: bool,
    pub theme: WeatherTheme,
    pub festival: Option<FestivalDef>,
}

pub struct Runtime {
    pub shared: Arc<Mutex<Shared>>,
    pub settings: Arc<Mutex<AppSettings>>,
    weather_tx: Sender<String>,
    news_tx: Sender<()>,
    ctx: egui::Context,
}

impl Runtime {
    pub fn start(ctx: egui::Context) -> Arc<Self> {
        let settings = Arc::new(Mutex::new(config::load_settings()));
        let shared = Arc::new(Mutex::new(Shared {
            theme: WeatherTheme::Cloudy,
            festival: calendar::festival_today(),
            ..Shared::default()
        }));
        let (weather_tx, weather_rx) = mpsc::channel::<String>();
        let (news_tx, news_rx) = mpsc::channel::<()>();

        // 天气请求Worker：每次请求同步拉取，失败保留上次缓存。
        {
            let shared = shared.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                for city in weather_rx {
                    {
                        let mut s = shared.lock().unwrap();
                        s.loading_weather = true;
                        s.weather_error.clear();
                    }
                    ctx.request_repaint();
                    match crate::weather::fetch_weather(&city) {
                        Ok(data) => {
                            let mut s = shared.lock().unwrap();
                            s.theme = theme::code_to_theme(data.current.weather_code, !data.current.is_day || theme::is_night_now());
                            s.weather = Some(data);
                            s.weather_error.clear();
                            s.loading_weather = false;
                            s.festival = calendar::festival_today();
                        }
                        Err(e) => {
                            let mut s = shared.lock().unwrap();
                            s.weather_error = e;
                            s.loading_weather = false;
                        }
                    }
                    ctx.request_repaint();
                }
            });
        }

        // 新闻请求Worker：失败时保留旧列表并写入错误信息，避免把已有新闻清空。
        {
            let shared = shared.clone();
            let settings = settings.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                for _ in news_rx {
                    let cfg = settings.lock().unwrap().clone();
                    {
                        let mut s = shared.lock().unwrap();
                        s.loading_news = true;
                        s.news_error.clear();
                    }
                    ctx.request_repaint();
                    match news::fetch_news(&cfg) {
                        Ok(items) => {
                            let mut s = shared.lock().unwrap();
                            s.news = Arc::new(items);
                            s.news_error.clear();
                            s.loading_news = false;
                        }
                        Err(e) => {
                            let mut s = shared.lock().unwrap();
                            s.news_error = e;
                            s.loading_news = false;
                        }
                    }
                    ctx.request_repaint();
                }
            });
        }

        // 每 30 分钟自动刷新天气与新闻，并顺带刷新节日皮肤（跨天生效）。
        {
            let weather_tx = weather_tx.clone();
            let news_tx = news_tx.clone();
            let settings = settings.clone();
            let shared = shared.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(30 * 60));
                news::invalidate_cache();
                if let Ok(mut s) = shared.lock() {
                    s.festival = calendar::festival_today();
                }
                let city = settings.lock().unwrap().city.clone();
                let _ = weather_tx.send(city);
                let _ = news_tx.send(());
            });
        }

        // 提醒定时器：按整分钟对齐检查，只读取共享天气数据，不额外发网络请求。
        {
            let settings = settings.clone();
            let shared = shared.clone();
            std::thread::spawn(move || reminders::run_loop(settings, shared));
        }

        let runtime = Arc::new(Self { shared, settings, weather_tx, news_tx, ctx });
        {
            let city = runtime.settings.lock().unwrap().city.clone();
            runtime.refresh_weather(city);
        }
        runtime.refresh_news();
        runtime
    }

    pub fn refresh_weather(&self, city: String) {
        let _ = self.weather_tx.send(city);
    }

    pub fn refresh_news(&self) {
        news::invalidate_cache();
        let _ = self.news_tx.send(());
    }

    pub fn show_window(&self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    }

    pub fn hide_window(&self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    pub fn save_settings(&self) {
        let cfg = self.settings.lock().unwrap();
        config::save_settings(&cfg);
    }

    pub fn settings_snapshot(&self) -> AppSettings {
        self.settings.lock().unwrap().clone()
    }
}
