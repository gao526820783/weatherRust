//! Windows 原生窗口辅助：托盘显示/隐藏、拖动、位置持久化、单实例互斥。

#[cfg(windows)]
mod imp {
    use crate::config::{self, WindowPos};
    use windows_sys::Win32::Foundation::{GetLastError, HANDLE, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetCursorPos, GetSystemMetrics, GetWindowRect, SetForegroundWindow,
        SetWindowPos, ShowWindow, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW,
    };

    const TITLE: &str = "天气 · 日历 · 新闻";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn find_main() -> Option<usize> {
        let title = wide(TITLE);
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) } as usize;
        (hwnd != 0).then_some(hwnd)
    }

    fn as_hwnd(hwnd: usize) -> *mut std::ffi::c_void {
        hwnd as *mut std::ffi::c_void
    }

    fn position_on_screen(x: i32, y: i32) -> bool {
        // 使用虚拟桌面范围（覆盖全部显示器，副屏/左侧屏原点可为负）。
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        x >= vx && y >= vy && x < vx + vw - 80 && y < vy + vh - 40
    }

    pub fn show_main() {
        if let Some(hwnd) = find_main() {
            if let Some(pos) = config::load_window_pos() {
                if position_on_screen(pos.x, pos.y) {
                    unsafe {
                        SetWindowPos(as_hwnd(hwnd), std::ptr::null_mut(), pos.x, pos.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            }
            unsafe {
                ShowWindow(as_hwnd(hwnd), SW_SHOW);
                SetForegroundWindow(as_hwnd(hwnd));
            }
        }
    }

    /// 当前鼠标的屏幕坐标（物理像素，与 GetWindowRect 同一坐标系）。
    pub fn cursor_pos() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        unsafe { (GetCursorPos(&mut p) != 0).then_some((p.x, p.y)) }
    }

    /// 当前窗口左上角的屏幕坐标。
    pub fn window_pos() -> Option<(i32, i32)> {
        let hwnd = find_main()?;
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            (GetWindowRect(as_hwnd(hwnd), &mut rect) != 0).then_some((rect.left, rect.top))
        }
    }

    /// 拖动时设置窗口左上角绝对位置；位置未变化时不重复调用 SetWindowPos，避免抖动。
    pub fn move_to(x: i32, y: i32) {
        let Some(hwnd) = find_main() else { return };
        if window_pos() == Some((x, y)) {
            return;
        }
        unsafe {
            SetWindowPos(as_hwnd(hwnd), std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    pub fn save_current_position() {
        let Some(hwnd) = find_main() else { return };
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            if GetWindowRect(as_hwnd(hwnd), &mut rect) != 0 {
                config::save_window_pos(WindowPos { x: rect.left, y: rect.top });
            }
        }
    }

    /// Win10 透明窗口的 DWM 合成会在四角留白点，用 SetWindowRgn 裁掉圆角外区域；
    /// 半径略大于自绘抗锯齿遮罩（14px），不切内部内容，边缘平滑由遮罩提供。
    pub fn apply_round_corners() {
        let Some(hwnd) = find_main() else { return };
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            if GetWindowRect(as_hwnd(hwnd), &mut rect) == 0 {
                return;
            }
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            // 内缩 1px 裁掉 Win10 DWM 透明窗口顶部残留的 1px 浅色边线。
            let rgn = CreateRoundRectRgn(1, 1, w, h, 30, 30);
            if !rgn.is_null() && SetWindowRgn(as_hwnd(hwnd), rgn, 1) == 0 {
                DeleteObject(rgn);
            }
        }
    }

    /// 单实例：返回 true 表示本进程是第一个实例；返回 false 时应聚焦已有窗口并退出。
    pub fn acquire_single_instance() -> bool {
        let name = wide("Local\\MyWetherPureRustSingleInstance");
        let handle: HANDLE = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
        if handle.is_null() {
            return true;
        }
        let already = unsafe { GetLastError() } == 183; // ERROR_ALREADY_EXISTS
        if already {
            show_main();
        }
        !already
    }

}

#[cfg(windows)]
pub use imp::{acquire_single_instance, apply_round_corners, cursor_pos, move_to, save_current_position, show_main, window_pos};

#[cfg(not(windows))]
pub fn acquire_single_instance() -> bool { true }
#[cfg(not(windows))]
pub fn apply_round_corners() {}
#[cfg(not(windows))]
pub fn show_main() {}
#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> { None }
#[cfg(not(windows))]
pub fn window_pos() -> Option<(i32, i32)> { None }
#[cfg(not(windows))]
pub fn move_to(_x: i32, _y: i32) {}
#[cfg(not(windows))]
pub fn save_current_position() {}
