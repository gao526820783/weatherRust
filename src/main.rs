// 纯 Rust 桌面天气日历新闻小组件：egui 绘制 UI，无 WebView / Node / Tauri。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calendar;
mod cities;
mod config;
mod news;
mod reminders;
mod runtime;
mod theme;
mod tray;
mod ui;
mod weather;
mod window;

use eframe::egui::ViewportBuilder;
use runtime::Runtime;
use ui::WidgetApp;

const TITLE: &str = "天气 · 日历 · 新闻";

fn main() {
    #[cfg(windows)]
    if !window::acquire_single_instance() {
        return;
    }

    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([320.0, 335.0])
            .with_position([40.0, 40.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false),
        ..Default::default()
    };

    let _ = eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            let runtime = Runtime::start(ctx.clone());
            Ok(Box::new(WidgetApp::new(ctx, runtime)))
        }),
    );
}
