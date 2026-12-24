//! 常驻托盘：左键显示主窗口，右键菜单（显示 / 刷新天气 / 刷新新闻 / 设置 / 退出）。

use std::sync::{Arc, Mutex};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Default)]
pub struct TrayCommands {
    pub show: bool,
    pub refresh_weather: bool,
    pub refresh_news: bool,
    pub open_settings: bool,
    pub quit: bool,
}

pub struct Tray {
    #[allow(dead_code)]
    pub icon: TrayIcon,
    pub commands: Arc<Mutex<TrayCommands>>,
}

fn tray_icon() -> Icon {
    let img = image::load_from_memory(include_bytes!("../data/icon.png"))
        .expect("内置托盘图标解码失败")
        .to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).expect("托盘图标创建失败")
}

pub fn build(ctx: egui::Context) -> Tray {
    let commands = Arc::new(Mutex::new(TrayCommands::default()));
    let menu = Menu::new();
    let show = MenuItem::with_id("show", "显示主窗口", true, None);
    let refresh = MenuItem::with_id("refresh", "刷新天气", true, None);
    let refresh_news = MenuItem::with_id("refresh-news", "刷新新闻", true, None);
    let settings = MenuItem::with_id("settings", "设置", true, None);
    let quit = MenuItem::with_id("quit", "退出程序", true, None);
    let sep = PredefinedMenuItem::separator();
    let _ = menu.append_items(&[&show, &sep, &refresh, &refresh_news, &settings, &sep, &quit]);

    let cmd = commands.clone();
    let c = ctx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let id = event.id.as_ref();
        let mut guard = cmd.lock().unwrap();
        match id {
            "show" => guard.show = true,
            "refresh" => guard.refresh_weather = true,
            "refresh-news" => guard.refresh_news = true,
            "settings" => {
                guard.show = true;
                guard.open_settings = true;
            }
            "quit" => guard.quit = true,
            _ => return,
        }
        c.request_repaint();
    }));

    let cmd = commands.clone();
    let c = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            cmd.lock().unwrap().show = true;
            c.request_repaint();
        }
    }));

    let icon = TrayIconBuilder::new()
        .with_icon(tray_icon())
        .with_tooltip("天气 · 日历 · 新闻")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .expect("托盘创建失败");

    Tray { icon, commands }
}
