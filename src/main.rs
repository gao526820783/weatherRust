// 纯 Rust 桌面天气日历新闻小组件：egui 绘制 UI，Win32 分层窗口 + CPU 光栅化，无 WebView / Node / OpenGL。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calendar;
mod cities;
mod config;
mod host;
mod news;
mod reminders;
mod runtime;
mod theme;
mod tray;
mod ui;
mod weather;
mod window;

// Windows 默认堆分配器不主动归还空闲页；mimalloc 减少常驻提交。
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use egui::Context;
use runtime::Runtime;
use ui::WidgetApp;

fn main() {
    #[cfg(windows)]
    if !window::acquire_single_instance() {
        return;
    }

    let ctx = Context::default();
    let runtime = Runtime::start(ctx.clone());
    let app = WidgetApp::new(ctx.clone(), runtime);
    host::run(app, ctx);
}
