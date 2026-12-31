//! 轻量 Win32 宿主：分层窗口 + CPU 光栅化 egui 的 tessellated primitives。
//! 不创建 OpenGL / Direct3D 上下文，避免 Windows 显卡驱动把 400MB+ 用户态映射
//! 拖进进程；绘制结果与 egui 自带后端一致（同一套 mesh / 字形 atlas）。

use crate::{ui::WidgetApp, window};
use egui::{
    ClippedPrimitive, Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit,
    PointerButton, Pos2, RawInput, TextureId, TouchPhase, Vec2,
};
use egui::epaint::Primitive;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DeleteDC,
    DeleteObject, GetDC, ReleaseDC, SelectObject, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HDC, HBITMAP,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_A, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
    VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VK_Z,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowRect,
    IsWindowVisible, KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, ULW_ALPHA, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SHOWWINDOW,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_POPUP, WNDCLASSW,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const TITLE: &str = "天气 · 日历 · 新闻";
const LOGICAL_W: f32 = 320.0;
const LOGICAL_H: f32 = 335.0;
const TIMER_ID: usize = 1;

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static FOCUSED: AtomicBool = AtomicBool::new(false);
static DIRTY: AtomicBool = AtomicBool::new(true);
static DPI: AtomicU32 = AtomicU32::new(96);
static HWND_MAIN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn ppp() -> f32 {
    (DPI.load(Ordering::Relaxed).max(96) as f32) / 96.0
}

fn modifiers() -> Modifiers {
    unsafe {
        Modifiers {
            alt: GetKeyState(VK_MENU as i32) < 0,
            ctrl: GetKeyState(VK_CONTROL as i32) < 0,
            shift: GetKeyState(VK_SHIFT as i32) < 0,
            command: false,
            mac_cmd: false,
        }
    }
}

fn event_pos(lp: LPARAM, scale: f32) -> Pos2 {
    let x = ((lp & 0xffff) as i16) as f32 / scale;
    let y = (((lp >> 16) & 0xffff) as i16) as f32 / scale;
    Pos2::new(x, y)
}

fn push(ev: Event) {
    EVENTS.lock().unwrap().push(ev);
    DIRTY.store(true, Ordering::SeqCst);
}

fn vk_to_key(vk: u32) -> Option<Key> {
    match vk as u16 {
        VK_TAB => Some(Key::Tab),
        VK_ESCAPE => Some(Key::Escape),
        VK_BACK => Some(Key::Backspace),
        VK_RETURN => Some(Key::Enter),
        VK_SPACE => Some(Key::Space),
        VK_UP => Some(Key::ArrowUp),
        VK_DOWN => Some(Key::ArrowDown),
        VK_LEFT => Some(Key::ArrowLeft),
        VK_RIGHT => Some(Key::ArrowRight),
        VK_HOME => Some(Key::Home),
        VK_END => Some(Key::End),
        VK_DELETE => Some(Key::Delete),
        VK_A..=VK_Z => {
            let b = b'A' + (vk as u16 - VK_A) as u8;
            Key::from_name(std::str::from_utf8(&[b]).unwrap())
        }
        _ => None,
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => { DIRTY.store(true, Ordering::SeqCst); 0 }
        WM_DPICHANGED => {
            DPI.store(((w as u32) & 0xffff).max(96), Ordering::SeqCst);
            DIRTY.store(true, Ordering::SeqCst);
            0
        }
        WM_SHOWWINDOW => {
            DIRTY.store(true, Ordering::SeqCst);
            if w != 0 { SetForegroundWindow(hwnd); }
            0
        }
        WM_PAINT | WM_SIZE | WM_MOUSELEAVE => {
            DIRTY.store(true, Ordering::SeqCst);
            if msg == WM_MOUSELEAVE { push(Event::PointerGone); }
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETFOCUS => {
            FOCUSED.store(true, Ordering::SeqCst);
            push(Event::WindowFocused(true));
            0
        }
        WM_KILLFOCUS => {
            FOCUSED.store(false, Ordering::SeqCst);
            push(Event::WindowFocused(false));
            0
        }
        WM_MOUSEMOVE => { push(Event::PointerMoved(event_pos(l, ppp()))); 0 }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let button = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONUP => PointerButton::Primary,
                WM_RBUTTONDOWN | WM_RBUTTONUP => PointerButton::Secondary,
                _ => PointerButton::Middle,
            };
            let pressed = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
            push(Event::PointerButton {
                pos: event_pos(l, ppp()),
                button,
                pressed,
                modifiers: modifiers(),
            });
            if pressed { SetForegroundWindow(hwnd); }
            0
        }
        WM_MOUSEWHEEL => {
            let lines = ((w >> 16) as i16) as f32 / 120.0;
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            let mods = modifiers();
            push(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: Vec2::new(0.0, lines),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Wheel,
                modifiers: mods,
            });
            let _ = p;
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP => {
            let pressed = msg != WM_KEYUP;
            let vk = w as u32;
            if let Some(key) = vk_to_key(vk) {
                push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: modifiers(),
                });
            }
            0
        }
        WM_CHAR => {
            let ch = w as u32;
            if ch >= 0x20 && ch != 0x7f {
                if let Some(c) = char::from_u32(ch) {
                    push(Event::Text(c.to_string()));
                }
            }
            0
        }
        WM_CLOSE => {
            window::save_current_position();
            ShowWindow(hwnd, 0); // SW_HIDE
            DIRTY.store(true, Ordering::SeqCst);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_ID);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[derive(Clone)]
struct Tex {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

fn apply_textures(tex: &mut HashMap<TextureId, Tex>, delta: egui::TexturesDelta) {
    for id in &delta.free {
        tex.remove(id);
    }
    for (id, deltas) in &delta.set {
        for d in deltas {
            let egui::ImageData::Color(img) = &d.image;
            let [iw, ih] = img.resolution();
            let pixels = img.pixels();
            if let Some([ox, oy]) = d.pos {
                if let Some(cur) = tex.get_mut(&id) {
                    for y in 0..ih {
                        let dy = oy + y;
                        if dy >= cur.h { break; }
                        for x in 0..iw {
                            let dx = ox + x;
                            if dx >= cur.w { break; }
                            let c = pixels[y * iw + x];
                            let o = (dy * cur.w + dx) * 4;
                            cur.rgba[o..o + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                        }
                    }
                }
            } else {
                let mut rgba = Vec::with_capacity(iw * ih * 4);
                for c in pixels {
                    rgba.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                }
                tex.insert(*id, Tex { w: iw, h: ih, rgba });
            }
        }
    }
}

fn sample_bilinear(t: &Tex, u: f32, v: f32) -> [f32; 4] {
    let fx = (u * t.w as f32 - 0.5).clamp(0.0, (t.w.saturating_sub(1)) as f32);
    let fy = (v * t.h as f32 - 0.5).clamp(0.0, (t.h.saturating_sub(1)) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(t.w - 1);
    let y1 = (y0 + 1).min(t.h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let at = |x: usize, y: usize| -> [f32; 4] {
        let o = (y * t.w + x) * 4;
        [
            t.rgba[o] as f32 / 255.0,
            t.rgba[o + 1] as f32 / 255.0,
            t.rgba[o + 2] as f32 / 255.0,
            t.rgba[o + 3] as f32 / 255.0,
        ]
    };
    let a = at(x0, y0);
    let b = at(x1, y0);
    let c = at(x0, y1);
    let d = at(x1, y1);
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = a[i] + (b[i] - a[i]) * tx;
        let bot = c[i] + (d[i] - c[i]) * tx;
        out[i] = top + (bot - top) * ty;
    }
    out
}

struct FrameBuffer {
    hdc: HDC,
    dib: HBITMAP,
    old: HBITMAP,
    bits: *mut u8,
    w: usize,
    h: usize,
}

impl FrameBuffer {
    unsafe fn new() -> Self {
        Self { hdc: CreateCompatibleDC(std::ptr::null_mut()), dib: std::ptr::null_mut(), old: std::ptr::null_mut(), bits: std::ptr::null_mut(), w: 0, h: 0 }
    }

    unsafe fn resize(&mut self, w: usize, h: usize) {
        if self.w == w && self.h == h && !self.dib.is_null() { return; }
        if !self.dib.is_null() {
            SelectObject(self.hdc, self.old);
            DeleteObject(self.dib);
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w as i32;
        bmi.bmiHeader.biHeight = -(h as i32); // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        bmi.bmiHeader.biSizeImage = (w * h * 4) as u32;
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(self.hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() { return; }
        let old = SelectObject(self.hdc, dib);
        self.dib = dib;
        self.old = old;
        self.bits = bits as *mut u8;
        self.w = w;
        self.h = h;
    }

    unsafe fn as_slice(&mut self) -> &mut [u8] {
        std::slice::from_raw_parts_mut(self.bits, self.w * self.h * 4)
    }

    #[inline]
    unsafe fn blend(&mut self, x: usize, y: usize, r: f32, g: f32, b: f32, a: f32, clip: (i32, i32, i32, i32)) {
        if a <= 0.001 { return; }
        let xi = x as i32;
        let yi = y as i32;
        if xi < clip.0 || yi < clip.1 || xi >= clip.2 || yi >= clip.3 { return; }
        if x >= self.w || y >= self.h { return; }
        let a = a.min(1.0);
        let o = (y * self.w + x) * 4;
        let p = self.bits;
        let da = *p.add(o + 3) as f32 / 255.0;
        let dr = *p.add(o + 2) as f32 / 255.0;
        let dg = *p.add(o + 1) as f32 / 255.0;
        let db = *p.add(o) as f32 / 255.0;
        let inv = 1.0 - a;
        *p.add(o) = ((b * a + db * inv) * 255.0 + 0.5) as u8;
        *p.add(o + 1) = ((g * a + dg * inv) * 255.0 + 0.5) as u8;
        *p.add(o + 2) = ((r * a + dr * inv) * 255.0 + 0.5) as u8;
        *p.add(o + 3) = ((a + da * inv) * 255.0 + 0.5) as u8;
    }

    unsafe fn draw_mesh(&mut self, mesh: &egui::Mesh, textures: &HashMap<TextureId, Tex>, clip: (i32, i32, i32, i32)) {
        let tex = textures.get(&mesh.texture_id);
        let verts = &mesh.vertices;
        for tri in mesh.indices.chunks_exact(3) {
            let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if i2 >= verts.len() { continue; }
            let (v0, v1, v2) = (&verts[i0], &verts[i1], &verts[i2]);
            let area = (v1.pos.x - v0.pos.x) * (v2.pos.y - v0.pos.y)
                - (v1.pos.y - v0.pos.y) * (v2.pos.x - v0.pos.x);
            if area.abs() < 1e-5 { continue; }
            let inv_area = 1.0 / area;
            let min_x = v0.pos.x.min(v1.pos.x).min(v2.pos.x).max(clip.0 as f32).floor().max(0.0) as usize;
            let max_x = v0.pos.x.max(v1.pos.x).max(v2.pos.x).min(clip.2 as f32).ceil().min(self.w as f32) as usize;
            let min_y = v0.pos.y.min(v1.pos.y).min(v2.pos.y).max(clip.1 as f32).floor().max(0.0) as usize;
            let max_y = v0.pos.y.max(v1.pos.y).max(v2.pos.y).min(clip.3 as f32).ceil().min(self.h as f32) as usize;
            for y in min_y..max_y {
                let py = y as f32 + 0.5;
                for x in min_x..max_x {
                    let px = x as f32 + 0.5;
                    let w0 = ((v1.pos.x - px) * (v2.pos.y - py) - (v1.pos.y - py) * (v2.pos.x - px)) * inv_area;
                    if w0 < -0.001 { continue; }
                    let w1 = ((v2.pos.x - px) * (v0.pos.y - py) - (v2.pos.y - py) * (v0.pos.x - px)) * inv_area;
                    if w1 < -0.001 { continue; }
                    let w2 = 1.0 - w0 - w1;
                    if w2 < -0.001 { continue; }
                    let mut r = (v0.color.r() as f32 * w0 + v1.color.r() as f32 * w1 + v2.color.r() as f32 * w2) / 255.0;
                    let mut g = (v0.color.g() as f32 * w0 + v1.color.g() as f32 * w1 + v2.color.g() as f32 * w2) / 255.0;
                    let mut b = (v0.color.b() as f32 * w0 + v1.color.b() as f32 * w1 + v2.color.b() as f32 * w2) / 255.0;
                    let mut a = (v0.color.a() as f32 * w0 + v1.color.a() as f32 * w1 + v2.color.a() as f32 * w2) / 255.0;
                    if let Some(t) = tex {
                        let u = v0.uv.x * w0 + v1.uv.x * w1 + v2.uv.x * w2;
                        let v = v0.uv.y * w0 + v1.uv.y * w1 + v2.uv.y * w2;
                        let s = sample_bilinear(t, u, v);
                        r *= s[0]; g *= s[1]; b *= s[2]; a *= s[3];
                    }
                    self.blend(x, y, r, g, b, a, clip);
                }
            }
        }
    }

    unsafe fn paint(&mut self, primitives: &[ClippedPrimitive], textures: &HashMap<TextureId, Tex>, ppp: f32) {
        self.as_slice().fill(0);
        for cp in primitives {
            let c = &cp.clip_rect;
            let clip = (
                c.left().max(0.0).ceil() as i32,
                c.top().max(0.0).ceil() as i32,
                c.right().ceil().min(self.w as f32) as i32,
                c.bottom().ceil().min(self.h as f32) as i32,
            );
            if clip.0 >= clip.2 || clip.1 >= clip.3 { continue; }
            match &cp.primitive {
                Primitive::Mesh(mesh) => self.draw_mesh(mesh, textures, clip),
                Primitive::Clear(rect) => {
                    // Clear 的 rect 以 point 为单位，需乘 ppp 转成物理像素。
                    let x0 = (rect.left() * ppp).max(clip.0 as f32).floor().max(0.0) as usize;
                    let y0 = (rect.top() * ppp).max(clip.1 as f32).floor().max(0.0) as usize;
                    let x1 = (rect.right() * ppp).min(clip.2 as f32).ceil().min(self.w as f32) as usize;
                    let y1 = (rect.bottom() * ppp).min(clip.3 as f32).ceil().min(self.h as f32) as usize;
                    let p = self.bits;
                    for y in y0..y1 {
                        let start = (y * self.w + x0) * 4;
                        let end = (y * self.w + x1) * 4;
                        std::ptr::write_bytes(p.add(start), 0, end - start);
                    }
                }
                Primitive::Callback(_) => {}
            }
        }
    }

    unsafe fn present(&self, hwnd: HWND) {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() { return; }
        let sz = SIZE { cx: self.w as i32, cy: self.h as i32 };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // pptDst 传 null：保持窗口当前位置，避免 GetWindowRect 的 DWM 边距
        // 在每帧 UpdateLayeredWindow 时累积漂移（也会让点击落点失准）。
        UpdateLayeredWindow(
            hwnd,
            screen,
            std::ptr::null(),
            &sz,
            self.hdc,
            &src,
            0,
            &blend,
            ULW_ALPHA,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

impl Drop for FrameBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_null() {
                SelectObject(self.hdc, self.old);
                DeleteObject(self.dib);
            }
            if !self.hdc.is_null() { DeleteDC(self.hdc); }
        }
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn run(mut app: WidgetApp, ctx: Context) {
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class = wide("MyWetherHost");
        let title = wide(TITLE);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance as HINSTANCE,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            40, 40, (LOGICAL_W * ppp()) as i32, (LOGICAL_H * ppp()) as i32,
            std::ptr::null_mut(), std::ptr::null_mut(), hinstance, std::ptr::null(),
        );
        HWND_MAIN.store(hwnd as usize, Ordering::SeqCst);
        DPI.store(GetDpiForWindow(hwnd).max(96), Ordering::SeqCst);
        let mut fb = FrameBuffer::new();
        let mut textures: HashMap<TextureId, Tex> = HashMap::new();
        SetTimer(hwnd, TIMER_ID, 50, None);

        let mut first = true;
        let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = std::mem::zeroed();
        loop {
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 { break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message == WM_DESTROY { break; }

            // 首帧必须无条件执行：窗口初始隐藏，要等首帧绘制后才显示。
            if !first && (IsWindowVisible(hwnd) == 0 || !DIRTY.swap(false, Ordering::SeqCst)) {
                continue;
            }

            let scale = ppp();
            let pw = (LOGICAL_W * scale).round() as usize;
            let ph = (LOGICAL_H * scale).round() as usize;
            fb.resize(pw, ph);

            let mut events = std::mem::take(&mut *EVENTS.lock().unwrap());
            // 首次进入直接给一个光标位置，避免首帧按钮悬停态闪烁。
            if first {
                let mut p = POINT { x: 0, y: 0 };
                if GetCursorPos(&mut p) != 0 {
                    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    if GetWindowRect(hwnd, &mut r) != 0 {
                        events.push(Event::PointerMoved(Pos2::new(
                            (p.x - r.left) as f32 / scale,
                            (p.y - r.top) as f32 / scale,
                        )));
                    }
                }
            }
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(LOGICAL_W, LOGICAL_H),
                )),
                time: Some(now_secs()),
                max_texture_side: Some(2048),
                focused: FOCUSED.load(Ordering::SeqCst),
                events,
                ..Default::default()
            };
            if let Some(vi) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
                vi.native_pixels_per_point = Some(scale);
            }
            input.events.insert(0, Event::ModifiersChanged(modifiers()));
            let output = ctx.run_ui(input, |ui| {
                if !first { app.logic(ui.ctx()); }
                app.ui(ui);
            });
            let was_first = first;
            first = false;
            if was_first { window::show_main(); }

            apply_textures(&mut textures, output.textures_delta);
            let primitives = ctx.tessellate(output.shapes, scale);
            fb.paint(&primitives, &textures, scale);
            fb.present(hwnd);
        }
    }
}
