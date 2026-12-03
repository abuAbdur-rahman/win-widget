use std::cell::Cell;
use std::io;

use chrono::{DateTime, Utc};
use chrono_tz::Africa::Lagos;
use std::ptr::{null, null_mut};
use std::time::SystemTime;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::appearance::{self, Appearance};
use crate::{media, system_tile, world_clock};

const EXIT: usize = 100;
const MANAGE: usize = 101;
const TIMER: usize = 1;
const PAINT_RETRY: usize = 2;
const TOGGLE_LOCK: usize = 102;
const TILE_SIZE: i32 = 176;
pub const BUILTIN_COUNT: usize = 5;
pub const WIDGET_COUNT: usize = 8;
const EXTRA_COUNT: usize = WIDGET_COUNT - BUILTIN_COUNT;

#[derive(Clone, Copy)]
pub enum ExtraWidget {
    Clock(usize),
    System,
}

impl ExtraWidget {
    fn setting(self) -> &'static str {
        match self {
            Self::Clock(zone) => world_clock::zone_name(zone),
            Self::System => "system",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        if value == "system" {
            return Some(Self::System);
        }
        world_clock::zone_index(value).map(Self::Clock)
    }
}

#[derive(Clone, Copy)]
struct Layout {
    locked: bool,
    positions: [Option<POINT>; WIDGET_COUNT],
}

const DEFAULT_LAYOUT: Layout = Layout {
    locked: true,
    positions: [None; WIDGET_COUNT],
};

#[derive(Clone, Copy)]
struct Drag {
    window: HWND,
    cursor: POINT,
    origin: POINT,
}
pub const LABELS: [windows_sys::core::PCWSTR; WIDGET_COUNT] = [
    w!("Lagos clock"),
    w!("Toronto clock"),
    w!("Lagos date"),
    w!("Now playing"),
    w!("System"),
    w!(""),
    w!(""),
    w!(""),
];

thread_local! {
    static PREVIEW_OPACITY: Cell<Option<u8>> = const { Cell::new(None) };
    static EXTRA: Cell<[Option<ExtraWidget>; EXTRA_COUNT]> = const { Cell::new([None; EXTRA_COUNT]) };
    static WINDOWS: Cell<[HWND; WIDGET_COUNT]> = const { Cell::new([null_mut(); WIDGET_COUNT]) };
    static HOVERED: Cell<HWND> = const { Cell::new(null_mut()) };
    static LAST_MINUTE: Cell<i64> = const { Cell::new(i64::MIN) };
    static LAST_SECOND: Cell<i64> = const { Cell::new(i64::MIN) };
    static MANAGER: Cell<HWND> = const { Cell::new(null_mut()) };
    static LAYOUT: Cell<Layout> = const { Cell::new(DEFAULT_LAYOUT) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static VISIBLE: Cell<u8> = const { Cell::new(0b111) };
}

pub fn run() -> io::Result<()> {
    // Local mutexes are scoped to the signed-in Windows session.
    let instance_lock = unsafe { CreateMutexW(null(), 0, w!("Local\\DeskTiles.Clock")) };
    if instance_lock.is_null() {
        return Err(io::Error::last_os_error());
    }
    let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let result = if already_running {
        if !crate::manager::request_show() {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    w!(
                        "DeskTiles is already running, but its manager is unavailable. To switch builds, right-click a desktop widget, choose Exit DeskTiles, then launch this copy again."
                    ),
                    w!("DeskTiles"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }
        Ok(())
    } else {
        run_widgets()
    };
    unsafe { CloseHandle(instance_lock) };
    result
}

fn run_widgets() -> io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = w!("DeskTilesClock");
        let window_class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(io::Error::last_os_error());
        }

        let mut windows = [null_mut(); WIDGET_COUNT];
        for (window, label) in windows.iter_mut().zip(LABELS) {
            *window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class,
                label,
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return Err(io::Error::last_os_error());
            }
        }

        WINDOWS.set(windows);
        VISIBLE.set(load_visibility());
        LAYOUT.set(load_layout());
        load_appearance();
        world_clock::load();
        if let Ok(data) = settings_path("extra-widgets").and_then(std::fs::read_to_string) {
            let mut lines = data.lines();
            EXTRA.set(std::array::from_fn(|_| {
                lines.next().and_then(ExtraWidget::parse)
            }));
        }
        update_clock_names();
        media::set_visible(VISIBLE.get() & (1 << media::INDEX) != 0);
        for (index, window) in windows.into_iter().enumerate() {
            position_widget(window, index);
        }
        refresh_appearance();
        update_desktop();
        if SetTimer(windows[0], TIMER, 250, None) == 0 {
            return Err(io::Error::last_os_error());
        }

        let manager = crate::manager::create(instance)?;
        MANAGER.set(manager);
        crate::manager::show(manager);

        let mut message = MSG::default();
        loop {
            match GetMessageW(&mut message, null_mut(), 0, 0) {
                -1 => return Err(io::Error::last_os_error()),
                0 => return Ok(()),
                _ if IsWindowVisible(manager) != 0 && IsDialogMessageW(manager, &message) != 0 => {}
                _ => {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
}

pub fn report_error(error: &io::Error) {
    show_error("DeskTiles could not start.", error);
}

pub fn show_error(context: &str, error: &io::Error) {
    let message: Vec<u16> = format!("{context}\n{error}")
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe { MessageBoxW(null_mut(), message.as_ptr(), w!("DeskTiles"), MB_ICONERROR) };
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER if wparam == TIMER => {
            if let Some(drag) = DRAG.get() {
                if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
                    move_drag(drag.window);
                } else {
                    finish_drag(drag.window);
                }
            }
            update_desktop();
            refresh_hover();
            if media::poll() {
                unsafe { InvalidateRect(WINDOWS.get()[media::INDEX], null(), 0) };
            }
            let second = DateTime::<Utc>::from(SystemTime::now()).timestamp();
            let minute = second.div_euclid(60);
            let windows = WINDOWS.get();
            if LAST_MINUTE.replace(minute) != minute {
                crate::manager::refresh_layout(MANAGER.get());
                for (index, window) in windows.into_iter().enumerate() {
                    if !is_system(index)
                        && index != media::INDEX
                        && unsafe { IsWindowVisible(window) } != 0
                    {
                        unsafe { InvalidateRect(window, null(), 0) };
                    }
                }
            }
            if LAST_SECOND.replace(second) != second
                && (0..WIDGET_COUNT)
                    .any(|index| is_system(index) && visibility() & (1 << index) != 0)
            {
                system_tile::sample();
                for (index, window) in windows.into_iter().enumerate() {
                    if is_system(index) && visibility() & (1 << index) != 0 {
                        unsafe { InvalidateRect(window, null(), 0) };
                    }
                }
            }
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if let Some(index) = widget_index(window) {
                position_widget(window, index);
            }
        }
        WM_DPICHANGED => unsafe {
            let bounds = &*(lparam as *const RECT);
            let point = POINT {
                x: bounds.left,
                y: bounds.top,
            };
            if let Some(index) = widget_index(window) {
                let center = POINT {
                    x: point.x + (bounds.right - bounds.left) / 2,
                    y: point.y + (bounds.bottom - bounds.top) / 2,
                };
                let size = tile_size(index, (wparam as u16) as i32);
                place_widget(window, point, work_area(center), size);
            }
        },
        WM_SETCURSOR if over_lock(window) || media_action(window).is_some() || !layout_locked() => {
            let cursor = if over_lock(window) || media_action(window).is_some() {
                IDC_HAND
            } else {
                IDC_SIZEALL
            };
            unsafe { SetCursor(LoadCursorW(null_mut(), cursor)) };
            return 1;
        }
        WM_LBUTTONDOWN if over_lock(window) => toggle_layout_lock(),
        WM_LBUTTONDOWN => {
            if let Some(action) = media_action(window) {
                media::send(action);
            } else if !layout_locked() {
                start_drag(window);
            }
        }
        WM_MOUSEMOVE => {
            move_drag(window);
            refresh_hover();
        }
        WM_LBUTTONUP => finish_drag(window),
        WM_CAPTURECHANGED => {
            if DRAG.get().is_some_and(|drag| drag.window == window) {
                DRAG.set(None);
                if let Some(index) = widget_index(window) {
                    position_widget(window, index);
                }
            }
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => paint_widget(window),
        WM_TIMER if wparam == PAINT_RETRY => unsafe {
            KillTimer(window, PAINT_RETRY);
            InvalidateRect(window, null(), 0);
        },
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_RBUTTONUP => show_menu(window),
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

fn widget_index(window: HWND) -> Option<usize> {
    WINDOWS.get().iter().position(|&widget| widget == window)
}

fn work_area(point: POINT) -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}

fn tile_size(index: usize, dpi: i32) -> (i32, i32) {
    let width = if index == media::INDEX || is_system(index) {
        2 * TILE_SIZE + 12
    } else {
        TILE_SIZE
    };
    (width * dpi / 96, TILE_SIZE * dpi / 96)
}

fn place_widget(window: HWND, point: POINT, area: RECT, (width, height): (i32, i32)) {
    let x = point
        .x
        .clamp(area.left, (area.right - width).max(area.left));
    let y = point
        .y
        .clamp(area.top, (area.bottom - height).max(area.top));
    unsafe {
        let mut bounds = RECT::default();
        GetWindowRect(window, &mut bounds);
        let resize = bounds.right - bounds.left != width || bounds.bottom - bounds.top != height;
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        if resize {
            SetWindowPos(window, null_mut(), x, y, width, height, flags);
            round_window(window);
        } else if bounds.left != x || bounds.top != y {
            SetWindowPos(window, null_mut(), x, y, 0, 0, flags | SWP_NOSIZE);
        }
    }
}

fn position_widget(window: HWND, index: usize) {
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let (width, height) = tile_size(index, dpi);
    let (square, _) = tile_size(0, dpi);
    let gap = 12 * dpi / 96;
    let margin = 24 * dpi / 96;
    let saved = LAYOUT.get().positions[index];
    let area = work_area(saved.unwrap_or_default());
    let rows = ((area.bottom - area.top - margin + gap) / (height + gap)).max(1);
    let wide_tile = index == media::INDEX || is_system(index);
    let index = index as i32;
    let (column, row) = if index >= BUILTIN_COUNT as i32 {
        let offset = index - BUILTIN_COUNT as i32;
        (
            4 + 2 * (offset / rows) + i32::from(!wide_tile),
            offset % rows,
        )
    } else if index < media::INDEX as i32 {
        (index / rows, index % rows)
    } else {
        let wide = index - media::INDEX as i32;
        (
            (media::INDEX as i32 + rows - 1) / rows + 2 * (wide / rows),
            wide % rows,
        )
    };
    let point = saved.unwrap_or(POINT {
        x: area.right - width - margin - column * (square + gap),
        y: area.top + margin + row * (height + gap),
    });
    place_widget(window, point, area, (width, height));
}

fn round_window(window: HWND) {
    unsafe {
        let mut bounds = RECT::default();
        GetClientRect(window, &mut bounds);
        let diameter = 32 * GetDpiForWindow(window).max(96) as i32 / 96;
        let region = CreateRoundRectRgn(
            0,
            0,
            bounds.right + 1,
            bounds.bottom + 1,
            diameter,
            diameter,
        );
        if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

fn start_drag(window: HWND) {
    unsafe {
        let mut cursor = POINT::default();
        let mut bounds = RECT::default();
        if GetCursorPos(&mut cursor) != 0 && GetWindowRect(window, &mut bounds) != 0 {
            SetCapture(window);
            if GetCapture() == window {
                DRAG.set(Some(Drag {
                    window,
                    cursor,
                    origin: POINT {
                        x: bounds.left,
                        y: bounds.top,
                    },
                }));
            }
        }
    }
}

fn move_drag(window: HWND) {
    if let Some(drag) = DRAG.get().filter(|drag| drag.window == window) {
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) } != 0 {
            let point = POINT {
                x: drag.origin.x + cursor.x - drag.cursor.x,
                y: drag.origin.y + cursor.y - drag.cursor.y,
            };
            if let Some(index) = widget_index(window) {
                let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
                place_widget(window, point, work_area(cursor), tile_size(index, dpi));
            }
        }
    }
}

fn finish_drag(window: HWND) {
    if !DRAG.get().is_some_and(|drag| drag.window == window) {
        return;
    }
    move_drag(window);
    DRAG.set(None);
    unsafe { ReleaseCapture() };
    if let Some(index) = widget_index(window) {
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(window, &mut bounds) } != 0 {
            let mut layout = LAYOUT.get();
            layout.positions[index] = Some(POINT {
                x: bounds.left,
                y: bounds.top,
            });
            if save_layout(layout) {
                crate::manager::refresh_layout(MANAGER.get());
            } else {
                position_widget(window, index);
            }
        }
    }
}

fn update_desktop() {
    let windows = WINDOWS.get();
    let visible = visibility();
    unsafe {
        let desktop = GetShellWindow();
        let desktop_ready = !desktop.is_null() && IsWindowVisible(desktop) != 0;
        for (index, window) in windows.into_iter().enumerate() {
            if (!desktop_ready || visible & (1 << index) == 0) && IsWindowVisible(window) != 0 {
                ShowWindow(window, SW_HIDE);
            }
        }
        if !desktop_ready {
            return;
        }

        // Find the first non-widget window above the shell. Keep the visible widgets
        // together so each refresh preserves their order and normal apps can cover them.
        let mut previous = GetWindow(desktop, GW_HWNDPREV);
        while !previous.is_null() && windows.contains(&previous) {
            previous = GetWindow(previous, GW_HWNDPREV);
        }
        let mut insert_after = if previous.is_null()
            || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
        {
            HWND_TOP
        } else {
            previous
        };

        for (index, window) in windows.into_iter().enumerate() {
            if visible & (1 << index) == 0 {
                continue;
            }
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_SHOWNOACTIVATE);
            }
            if GetWindow(window, GW_HWNDPREV) != previous || IsWindowVisible(window) == 0 {
                SetWindowPos(
                    window,
                    insert_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
            }
            previous = window;
            insert_after = window;
        }
    }
}

pub fn buffered_paint(window: HWND, draw: impl FnOnce(HDC, RECT)) {
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut paint);
        let mut bounds = RECT::default();
        GetClientRect(window, &mut bounds);
        if !dc.is_null() && bounds.right > 0 && bounds.bottom > 0 {
            let buffer = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, bounds.right, bounds.bottom);
            if buffer.is_null() || bitmap.is_null() {
                draw(dc, bounds);
            } else {
                let previous = SelectObject(buffer, bitmap);
                draw(buffer, bounds);
                let rect = paint.rcPaint;
                BitBlt(
                    dc,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    buffer,
                    rect.left,
                    rect.top,
                    SRCCOPY,
                );
                SelectObject(buffer, previous);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !buffer.is_null() {
                DeleteDC(buffer);
            }
        }
        EndPaint(window, &paint);
    }
}

fn paint_widget(window: HWND) {
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        BeginPaint(window, &mut paint);
        // Keep the last composited frame on failure and retry without changing
        // the layered window mode.
        let drawn = paint_layered(window);
        EndPaint(window, &paint);
        if drawn {
            KillTimer(window, PAINT_RETRY);
        } else {
            SetTimer(window, PAINT_RETRY, 250, None);
        }
    }
}

fn paint_background(dc: HDC, bounds: RECT, dpi: i32, palette: &appearance::Palette) {
    paint_glass(dc, bounds, palette.edge, palette.surface);
    let scale = |pixels| pixels * dpi / 96;
    unsafe {
        let rim = CreateSolidBrush(palette.edge);
        if !rim.is_null() {
            FrameRect(
                dc,
                &RECT {
                    left: scale(10),
                    top: scale(7),
                    right: bounds.right - scale(10),
                    bottom: scale(9),
                },
                rim,
            );
            DeleteObject(rim);
        }
    }
}

fn paint_layered(window: HWND) -> bool {
    unsafe {
        let mut bounds = RECT::default();
        if GetClientRect(window, &mut bounds) == 0 {
            return false;
        }
        let width = bounds.right;
        let height = bounds.bottom;
        if width <= 0 || height <= 0 {
            return false;
        }

        let screen = CreateCompatibleDC(null_mut());
        if screen.is_null() {
            return false;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = null_mut();
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(screen);
            return false;
        }
        let previous = SelectObject(screen, bitmap);

        let palette = appearance::current().palette();
        let dpi = GetDpiForWindow(window).max(96) as i32;
        paint_background(screen, bounds, dpi, &palette);
        GdiFlush();

        let length = (width * height * 4) as usize;
        let backdrop = std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec();
        paint_contents(window, screen, bounds, &palette, dpi);

        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), length);
        composite(
            pixels,
            &backdrop,
            PREVIEW_OPACITY
                .get()
                .unwrap_or(appearance::current().opacity),
        );

        let size = SIZE {
            cx: width,
            cy: height,
        };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let drawn = UpdateLayeredWindow(
            window,
            null_mut(),
            null(),
            &size,
            screen,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );

        SelectObject(screen, previous);
        DeleteObject(bitmap);
        DeleteDC(screen);
        drawn != 0
    }
}

fn paint_contents(window: HWND, dc: HDC, rect: RECT, palette: &appearance::Palette, dpi: i32) {
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        let scale = |pixels| pixels * dpi / 96;
        let index = widget_index(window).unwrap_or(0);
        if !widget_exists(index) {
            return;
        }
        let icon = widget_icon(index);
        let accent = palette.accent[icon];
        if HOVERED.get() == window {
            let button = RECT {
                left: rect.right - scale(44),
                top: scale(12),
                right: rect.right - scale(12),
                bottom: scale(44),
            };
            crate::icons::rounded_surface(dc, button, scale(12), palette.sidebar, palette.edge);
            crate::icons::draw_lock(
                dc,
                button.left + scale(7),
                button.top + scale(7),
                scale(18),
                palette.text,
                palette.sidebar,
                layout_locked(),
            );
        }
        match index {
            media::INDEX => {
                crate::media_tile::paint(window, dc, palette);
                return;
            }
            _ if is_system(index) => {
                system_tile::paint(dc, palette, dpi);
                return;
            }
            _ => {}
        }
        let now = DateTime::<Utc>::from(SystemTime::now());
        let (label, value, size) = if index == 2 {
            let time = now.with_timezone(&Lagos);
            (
                time.format("%A  ·  LAGOS").to_string(),
                time.format("%d %b %Y").to_string(),
                20,
            )
        } else {
            let (label, time) = clock_display(index, now);
            (label, time, 48)
        };
        crate::icons::draw_widget_icon(dc, icon, scale(18), scale(18), scale(27), accent);
        let center = rect.right / 2;
        let alignment = SetTextAlign(dc, TA_CENTER);
        draw_text(dc, center, scale(60), scale(13), palette.muted, &label);
        let value_top = if index == 2 { 88 } else { 77 };
        draw_display(
            dc,
            center,
            scale(value_top),
            scale(size),
            palette.text,
            &value,
        );
        SetTextAlign(dc, alignment);
    }
}

/// Pixels the foreground touched stay opaque; untouched glass picks up the
/// requested background opacity. The layered surface needs premultiplied color
/// components, so both the color and the alpha carry the background opacity.
fn composite(pixels: &mut [u8], backdrop: &[u8], background: u8) {
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let start = index * 4;
        let opaque = pixel[..3] != backdrop[start..start + 3];
        // Keep a trace of alpha in the glass: Windows ignores fully transparent
        // pixels for hit testing, and widgets must stay draggable at 0%.
        let alpha = if opaque { 255 } else { background.max(1) };
        for channel in &mut pixel[..3] {
            *channel = (u32::from(*channel) * u32::from(alpha) / 255) as u8;
        }
        pixel[3] = alpha;
    }
}

fn paint_glass(dc: HDC, bounds: RECT, highlight: COLORREF, surface: COLORREF) {
    let vertex = |x, y, color: COLORREF| TRIVERTEX {
        x,
        y,
        Red: ((color & 0xff) << 8) as u16,
        Green: (color & 0xff00) as u16,
        Blue: ((color >> 8) & 0xff00) as u16,
        Alpha: 0,
    };
    let vertices = [
        vertex(bounds.left, bounds.top, highlight),
        vertex(bounds.right, bounds.bottom, surface),
    ];
    let mesh = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    unsafe {
        if GdiGradientFill(
            dc,
            vertices.as_ptr(),
            vertices.len() as u32,
            (&mesh as *const GRADIENT_RECT).cast(),
            1,
            GRADIENT_FILL_RECT_V,
        ) == 0
        {
            SetDCBrushColor(dc, surface);
            FillRect(dc, &bounds, GetStockObject(DC_BRUSH));
        }
    }
}

pub fn draw_text(dc: HDC, x: i32, y: i32, size: i32, color: COLORREF, text: &str) {
    draw_with_font(dc, x, y, size, color, text, false);
}

pub fn draw_display(dc: HDC, x: i32, y: i32, size: i32, color: COLORREF, text: &str) {
    draw_with_font(dc, x, y, size, color, text, true);
}

fn draw_with_font(dc: HDC, x: i32, y: i32, size: i32, color: COLORREF, text: &str, display: bool) {
    let text: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            if display { FW_SEMIBOLD } else { FW_NORMAL } as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            if display {
                w!("Segoe UI Variable Display")
            } else {
                w!("Segoe UI Variable Text")
            },
        );
        let old_font = if font.is_null() {
            null_mut()
        } else {
            SelectObject(dc, font)
        };
        SetTextColor(dc, color);
        TextOutW(dc, x, y, text.as_ptr(), text.len() as i32);
        if !font.is_null() {
            SelectObject(dc, old_font);
            DeleteObject(font);
        }
    }
}

fn show_menu(window: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let visible = visibility();
        for index in (0..WIDGET_COUNT).filter(|&index| widget_exists(index)) {
            let label: Vec<u16> = widget_name(index).encode_utf16().chain([0]).collect();
            let bit = 1 << index;
            let flags = if visible & bit != 0 {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            AppendMenuW(menu, MF_STRING | flags, index + 1, label.as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let lock_label = if layout_locked() {
            w!("Unlock layout")
        } else {
            w!("Lock layout")
        };
        AppendMenuW(menu, MF_STRING, TOGGLE_LOCK, lock_label);
        AppendMenuW(menu, MF_STRING, MANAGE, w!("Open DeskTiles"));
        AppendMenuW(menu, MF_STRING, EXIT, w!("Exit DeskTiles"));
        let mut point = POINT::default();
        if GetCursorPos(&mut point) != 0 {
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                window,
                null(),
            );
            match command as usize {
                EXIT => {
                    PostMessageW(window, WM_CLOSE, 0, 0);
                }
                TOGGLE_LOCK => toggle_layout_lock(),
                MANAGE => crate::manager::show(MANAGER.get()),
                item @ 1..=WIDGET_COUNT => toggle_widget(item - 1),
                _ => {}
            }
        }
        DestroyMenu(menu);
    }
}

pub fn widget_name(index: usize) -> String {
    match index {
        0 | 1 => format!("{} clock", world_clock::city(index)),
        2 => "Lagos date".into(),
        3 => "Now Playing".into(),
        _ => match extra_widget(index) {
            Some(ExtraWidget::Clock(zone)) => format!("{} clock", world_clock::zone_city(zone)),
            _ => "System".into(),
        },
    }
}

pub fn update_clock_names() {
    for (index, window) in WINDOWS.get().into_iter().enumerate() {
        if !widget_exists(index) {
            continue;
        }
        let title: Vec<u16> = widget_name(index).encode_utf16().chain([0]).collect();
        unsafe { SetWindowTextW(window, title.as_ptr()) };
    }
    repaint_widgets();
}

pub fn nudge_target(bounds: RECT, dx: i32, dy: i32) -> POINT {
    let mut target = POINT {
        x: bounds.left + dx,
        y: bounds.top + dy,
    };
    let current = unsafe { MonitorFromRect(&bounds, MONITOR_DEFAULTTONEAREST) };
    let area = work_area(POINT {
        x: bounds.left,
        y: bounds.top,
    });
    let center = POINT {
        x: bounds.left + (bounds.right - bounds.left) / 2,
        y: bounds.top + (bounds.bottom - bounds.top) / 2,
    };
    let probe = if dx > 0 && bounds.right >= area.right {
        Some(POINT {
            x: area.right,
            ..center
        })
    } else if dx < 0 && bounds.left <= area.left {
        Some(POINT {
            x: area.left - 1,
            ..center
        })
    } else if dy > 0 && bounds.bottom >= area.bottom {
        Some(POINT {
            y: area.bottom,
            ..center
        })
    } else if dy < 0 && bounds.top <= area.top {
        Some(POINT {
            y: area.top - 1,
            ..center
        })
    } else {
        None
    };
    if let Some(probe) = probe {
        let adjacent = unsafe { MonitorFromPoint(probe, MONITOR_DEFAULTTONULL) };
        if adjacent != current && !adjacent.is_null() {
            let area = work_area(probe);
            target.x = if dx < 0 {
                area.right - (bounds.right - bounds.left)
            } else if dx > 0 {
                area.left
            } else {
                target.x
            };
            target.y = if dy < 0 {
                area.bottom - (bounds.bottom - bounds.top)
            } else if dy > 0 {
                area.top
            } else {
                target.y
            };
            target.x = target.x.clamp(area.left, area.right - 1);
            target.y = target.y.clamp(area.top, area.bottom - 1);
        }
    }
    target
}

pub fn widget_bounds(index: usize) -> Option<RECT> {
    if !widget_exists(index) {
        return None;
    }
    let mut rect = RECT::default();
    let window = WINDOWS.get()[index];
    (unsafe { GetWindowRect(window, &mut rect) } != 0).then_some(rect)
}

pub fn set_widget_position(index: usize, position: POINT) -> bool {
    if layout_locked() {
        return false;
    }
    let mut layout = LAYOUT.get();
    layout.positions[index] = Some(position);
    if save_layout(layout) {
        position_widget(WINDOWS.get()[index], index);
        true
    } else {
        false
    }
}

fn extra_widget(index: usize) -> Option<ExtraWidget> {
    let slot = index.checked_sub(BUILTIN_COUNT)?;
    EXTRA.get().get(slot).copied().flatten()
}

pub fn widget_exists(index: usize) -> bool {
    index < BUILTIN_COUNT || extra_widget(index).is_some()
}

pub fn widget_icon(index: usize) -> usize {
    match extra_widget(index) {
        Some(ExtraWidget::Clock(_)) => 1,
        Some(ExtraWidget::System) => system_tile::INDEX,
        None => index.min(BUILTIN_COUNT - 1),
    }
}

pub fn is_system(index: usize) -> bool {
    index == system_tile::INDEX || matches!(extra_widget(index), Some(ExtraWidget::System))
}

pub fn clock_display(index: usize, now: DateTime<Utc>) -> (String, String) {
    match extra_widget(index) {
        Some(ExtraWidget::Clock(zone)) => world_clock::display_zone(zone, now),
        _ => world_clock::display(index, now),
    }
}

pub fn widget_slot_available() -> bool {
    EXTRA.get().iter().any(Option::is_none)
}

fn save_extra(widgets: [Option<ExtraWidget>; EXTRA_COUNT]) -> io::Result<()> {
    let data = widgets
        .map(|widget| widget.map_or("-", ExtraWidget::setting))
        .join("\n");
    write_setting("extra-widgets", data.as_bytes())?;
    EXTRA.set(widgets);
    Ok(())
}

pub fn add_widget(widget: ExtraWidget) -> io::Result<()> {
    let mut widgets = EXTRA.get();
    let slot = widgets
        .iter()
        .position(Option::is_none)
        .ok_or_else(|| io::Error::other("Remove an added widget before adding another."))?;
    let index = BUILTIN_COUNT + slot;
    let mut layout = LAYOUT.get();
    layout.positions[index] = None;
    if !save_layout(layout) {
        return Err(io::Error::other("Could not free the widget position."));
    }
    let next = VISIBLE.get() | (1 << index);
    save_visibility(next)?;
    widgets[slot] = Some(widget);
    save_extra(widgets)?;
    VISIBLE.set(next);
    let window = WINDOWS.get()[index];
    position_widget(window, index);
    update_clock_names();
    update_desktop();
    unsafe { InvalidateRect(window, null(), 0) };
    Ok(())
}

pub fn remove_widget(index: usize) -> io::Result<()> {
    if extra_widget(index).is_none() {
        return Ok(());
    }
    let mut widgets = EXTRA.get();
    widgets[index - BUILTIN_COUNT] = None;
    save_extra(widgets)?;
    update_desktop();
    Ok(())
}

pub fn visibility() -> u8 {
    VISIBLE.get()
        & (0..WIDGET_COUNT).fold(0, |mask, index| {
            mask | (u8::from(widget_exists(index)) << index)
        })
}

pub fn toggle_widget(index: usize) {
    if !widget_exists(index) {
        return;
    }
    let next = VISIBLE.get() ^ (1 << index);
    match save_visibility(next) {
        Ok(()) => {
            VISIBLE.set(next);
            if index == media::INDEX {
                media::set_visible(next & (1 << index) != 0);
            }
            if is_system(index) {
                system_tile::reset_cpu();
            }
            update_desktop();
        }
        Err(error) => show_error("Could not save widget visibility.", &error),
    }
    crate::manager::sync(MANAGER.get());
}

pub fn repaint_widgets() {
    for window in WINDOWS.get() {
        unsafe {
            if IsWindowVisible(window) != 0 {
                InvalidateRect(window, null(), 0);
            }
        }
    }
}

fn refresh_hover() {
    let mut point = POINT::default();
    let under_cursor = unsafe {
        if GetCursorPos(&mut point) == 0 {
            return;
        }
        WindowFromPoint(point)
    };
    let next = if widget_index(under_cursor).is_some() {
        under_cursor
    } else {
        null_mut()
    };
    let previous = HOVERED.replace(next);
    if previous != next {
        for window in [previous, next] {
            if !window.is_null() {
                unsafe { InvalidateRect(window, null(), 0) };
            }
        }
    }
}

fn media_action(window: HWND) -> Option<media::Action> {
    if widget_index(window) != Some(media::INDEX) || DRAG.get().is_some() {
        return None;
    }
    crate::media_tile::action_at_cursor(window)
}

fn over_lock(window: HWND) -> bool {
    let mut cursor = POINT::default();
    let mut rect = RECT::default();
    unsafe {
        let dpi = GetDpiForWindow(window).max(96) as i32;
        let scale = |value| value * dpi / 96;
        GetCursorPos(&mut cursor) != 0
            && ScreenToClient(window, &mut cursor) != 0
            && GetClientRect(window, &mut rect) != 0
            && (rect.right - scale(44)..rect.right - scale(12)).contains(&cursor.x)
            && (scale(12)..scale(44)).contains(&cursor.y)
    }
}

fn load_appearance() {
    if let Ok(data) = settings_path("appearance").and_then(std::fs::read)
        && let [light @ 0..=1, opacity] = data.as_slice()
    {
        appearance::set(Appearance {
            light: *light == 1,
            opacity: *opacity,
        });
    }
}

pub fn change_appearance(value: Appearance) {
    apply_appearance(value);
    crate::manager::sync(MANAGER.get());
}

/// Applies a background-opacity change without re-laying out the manager, so
/// dragging the slider stays smooth.
pub fn preview_opacity(opacity: u8) {
    PREVIEW_OPACITY.set(Some(opacity));
    refresh_appearance();
}

pub fn commit_opacity(opacity: u8) {
    let previewed = PREVIEW_OPACITY.replace(None).is_some();
    let current = appearance::current();
    if opacity != current.opacity {
        apply_appearance(Appearance { opacity, ..current });
    }
    if previewed {
        refresh_appearance();
    }
}

fn apply_appearance(value: Appearance) {
    match write_setting("appearance", &[u8::from(value.light), value.opacity]) {
        Ok(()) => {
            appearance::set(value);
            refresh_appearance();
        }
        Err(error) => show_error("Could not save appearance.", &error),
    }
}

fn refresh_appearance() {
    for window in WINDOWS.get() {
        unsafe { InvalidateRect(window, null(), 0) };
    }
}

pub fn settings_path(name: &str) -> io::Result<std::path::PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is unavailable"))?;
    Ok(std::path::PathBuf::from(local).join("DeskTiles").join(name))
}

fn load_visibility() -> u8 {
    settings_path("visibility")
        .and_then(std::fs::read)
        .ok()
        .and_then(|bytes| match bytes.as_slice() {
            [mask] => Some(*mask),
            _ => None,
        })
        .unwrap_or(0b1_0111)
}

fn save_visibility(mask: u8) -> io::Result<()> {
    write_setting("visibility", &[mask])
}

pub fn write_setting(name: &str, data: &[u8]) -> io::Result<()> {
    let path = settings_path(name)?;
    let directory = path.parent().expect("settings path has a parent");
    std::fs::create_dir_all(directory)?;
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, data)?;
    std::fs::rename(temporary, path)
}

pub fn layout_locked() -> bool {
    LAYOUT.get().locked
}

pub fn toggle_layout_lock() {
    if let Some(drag) = DRAG.get() {
        finish_drag(drag.window);
    }
    let mut layout = LAYOUT.get();
    layout.locked = !layout.locked;
    save_layout(layout);
    repaint_widgets();
    crate::manager::sync(MANAGER.get());
}

fn load_layout() -> Layout {
    let Ok(raw) = settings_path("layout").and_then(std::fs::read_to_string) else {
        return DEFAULT_LAYOUT;
    };
    let mut lines = raw.lines();
    let locked = match lines.next() {
        Some("locked") => true,
        Some("unlocked") => false,
        _ => return DEFAULT_LAYOUT,
    };
    let positions = std::array::from_fn(|_| {
        let (x, y) = lines.next()?.split_once(',')?;
        Some(POINT {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
        })
    });
    Layout { locked, positions }
}

fn save_layout(layout: Layout) -> bool {
    use std::fmt::Write;
    let mut data = if layout.locked {
        String::from("locked\n")
    } else {
        String::from("unlocked\n")
    };
    for position in layout.positions {
        if let Some(point) = position {
            let _ = writeln!(data, "{},{}", point.x, point.y);
        } else {
            data.push_str("-\n");
        }
    }
    match write_setting("layout", data.as_bytes()) {
        Ok(()) => {
            LAYOUT.set(layout);
            true
        }
        Err(error) => {
            show_error("Could not save the desktop layout.", &error);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_untouched_glass_takes_the_background_opacity() {
        let backdrop = [10, 20, 30, 0, 200, 210, 220, 0];
        let mut pixels = backdrop;
        pixels[4] = 255;
        composite(&mut pixels, &backdrop, 128);
        assert_eq!(&pixels[..4], &[5, 10, 15, 128]);
        assert_eq!(&pixels[4..], &[255, 210, 220, 255]);
    }

    #[test]
    fn transparent_glass_still_accepts_pointer_hits() {
        let backdrop = [10, 20, 30, 0];
        let mut pixels = backdrop;
        composite(&mut pixels, &backdrop, 0);
        assert_eq!(pixels[3], 1);
    }

    #[test]
    fn the_surface_stays_opaque_at_full_opacity() {
        let backdrop = [10, 20, 30, 0];
        let mut pixels = backdrop;
        composite(&mut pixels, &backdrop, 255);
        assert_eq!(pixels, [10, 20, 30, 255]);
    }
}
