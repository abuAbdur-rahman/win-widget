mod controls;
mod geometry;
mod updates;

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, SetScrollInfo, TBM_SETLINESIZE, TBM_SETPAGESIZE, TBM_SETPOS,
    TBM_SETRANGE, TBS_HORZ, TBS_NOTICKS, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::PCWSTR;
use windows_sys::w;

use self::controls::{Style, fill};
use self::geometry::{
    BODY, CONTROL, Frame, GAP, HEADING, ICON, INSET, Page, RADIUS, Rect, SMALL, TITLE,
};
use self::updates::{Action, Panel, Tone};
use crate::appearance;
use crate::clock::{
    buffered_paint, change_appearance, draw_display, draw_text, layout_locked, preview_opacity,
    toggle_layout_lock, toggle_widget, visibility, widget_name,
};
use crate::icons::{Symbol, app_icon, draw_symbol, rounded_surface};
use crate::{layout_preview, world_clock};

const CLASS: PCWSTR = w!("DeskTilesManager");
const SHOW_MANAGER: u32 = WM_APP + 1;
const EXIT: usize = 5;
const LOCK: usize = 6;
const UPDATE: usize = 7;
const UPDATE_STATUS: usize = 8;
const UPDATE_TIMER: usize = 2;
const DESKTOP: usize = 9;
const SETTINGS: usize = 10;
const LIGHT: usize = 11;
const DARK: usize = 12;
const OPACITY: usize = 13;
const OPACITY_VALUE: usize = 32;
const TBM_GETPOS: u32 = 0x0400;
const TB_THUMBTRACK: usize = 5;
const LAYOUT: usize = 18;
const CLOCK_ONE: usize = 19;
const CLOCK_TWO: usize = 20;
const SHORTCUT: usize = 21;
const UPDATE_DETAIL: usize = 22;
const PICK: usize = 23;
const LEFT: usize = 24;
const UP: usize = 25;
const DOWN: usize = 26;
const RIGHT: usize = 27;
const UNDO: usize = 28;
const SHOW_WIDGETS: usize = 29;
const SCROLL: usize = 30;
const LAYOUT_STATUS: usize = 31;
const ADD_WIDGET: usize = 33;
const PREVIOUS: usize = 34;
const PLAY_PAUSE: usize = 35;
const NEXT: usize = 36;
const WIDGETS: [usize; crate::clock::WIDGET_COUNT] = [1, 2, 3, 16, 17, 37, 38, 39];
const NAV: [usize; 3] = [DESKTOP, LAYOUT, SETTINGS];
const APPEARANCE: [usize; 2] = [LIGHT, DARK];
const MOVE_BUTTONS: [usize; 4] = [LEFT, UP, DOWN, RIGHT];

thread_local! {
    static PAGE: Cell<Page> = const { Cell::new(Page::Desktop) };
    static PORTABLE: Cell<bool> = const { Cell::new(true) };
    static SCROLL_Y: Cell<[i32; 3]> = const { Cell::new([0; 3]) };
    static WHEEL_REMAINDER: Cell<i32> = const { Cell::new(0) };
    static HOVER: Cell<HWND> = const { Cell::new(null_mut()) };
    static POINTER_FOCUS: Cell<HWND> = const { Cell::new(null_mut()) };
    static UPDATE_PANEL: RefCell<Panel> = const { RefCell::new(Panel::Idle) };
    static UPDATE_HAD_FOCUS: Cell<bool> = const { Cell::new(false) };
    static STATUS_FONTS: Cell<[HFONT; 4]> = const { Cell::new([null_mut(); 4]) };
}

pub fn create(instance: HINSTANCE) -> io::Result<HWND> {
    PORTABLE.set(!crate::shortcut::is_installed());
    unsafe {
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: app_icon(32),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let window = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            CLASS,
            w!("DeskTiles"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            940,
            680,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        let push = BS_PUSHBUTTON as u32;
        let radio = BS_AUTORADIOBUTTON as u32;
        let check = BS_AUTOCHECKBOX as u32;
        // Standard button types keep UI Automation's toggle and radio state. Only paint is custom.
        for (id, title, style) in [
            (DESKTOP, w!("Desktop"), radio | WS_GROUP),
            (LAYOUT, w!("Layout"), radio),
            (SETTINGS, w!("Settings"), radio),
            (LOCK, w!("Unlock layout"), push | WS_GROUP),
            (PICK, w!("Select widget to move"), push),
            (LEFT, w!("Move selected widget left"), push),
            (UP, w!("Move selected widget up"), push),
            (DOWN, w!("Move selected widget down"), push),
            (RIGHT, w!("Move selected widget right"), push),
            (UNDO, w!("Undo last widget move"), push),
            (SHOW_WIDGETS, w!("Show widgets"), push),
            (CLOCK_ONE, w!("Clock 1"), push),
            (CLOCK_TWO, w!("Clock 2"), push),
            (LIGHT, w!("Light theme"), radio | WS_GROUP),
            (DARK, w!("Dark theme"), radio),
            (WIDGETS[0], w!("Lagos clock"), check | WS_GROUP),
            (WIDGETS[1], w!("Toronto clock"), check),
            (WIDGETS[2], w!("Lagos date"), check),
            (WIDGETS[3], w!("Now Playing"), check),
            (WIDGETS[4], w!("System"), check),
            (WIDGETS[5], w!("Added widget"), check),
            (WIDGETS[6], w!("Added widget"), check),
            (WIDGETS[7], w!("Added widget"), check),
            (ADD_WIDGET, w!("Add widget"), push),
            (PREVIOUS, w!("Previous track"), push),
            (PLAY_PAUSE, w!("Play/Pause"), push),
            (NEXT, w!("Next track"), push),
            (UPDATE, w!("Check for updates"), push | WS_GROUP),
            (SHORTCUT, w!("Create portable shortcut"), push),
            (EXIT, w!("Quit DeskTiles"), push),
        ] {
            let button = create_child(
                window,
                instance,
                id,
                w!("BUTTON"),
                title,
                style | WS_TABSTOP | BS_NOTIFY as u32,
            )?;
            if SetWindowSubclass(button, Some(button_proc), 1, id) == 0 {
                return Err(io::Error::other("could not set up the manager's controls"));
            }
        }
        let opacity = create_child(
            window,
            instance,
            OPACITY,
            w!("msctls_trackbar32"),
            w!("Widget opacity"),
            TBS_HORZ | TBS_NOTICKS | WS_TABSTOP,
        )?;
        SendMessageW(opacity, TBM_SETRANGE, 1, (100 << 16) as isize);
        SendMessageW(opacity, TBM_SETPAGESIZE, 0, 10);
        SendMessageW(opacity, TBM_SETLINESIZE, 0, 1);
        if SetWindowSubclass(opacity, Some(slider_proc), 1, OPACITY) == 0 {
            return Err(io::Error::other("could not set up the manager's slider"));
        }
        create_child(
            window,
            instance,
            OPACITY_VALUE,
            w!("STATIC"),
            w!("88%"),
            // SS_RIGHT | SS_NOPREFIX | SS_CENTERIMAGE
            0x2 | 0x80 | 0x200,
        )?;
        // SS_ENDELLIPSIS and SS_NOPREFIX. The description can wrap to a second line.
        create_child(
            window,
            instance,
            UPDATE_STATUS,
            w!("STATIC"),
            w!(""),
            0x4000 | 0x80,
        )?;
        create_child(window, instance, UPDATE_DETAIL, w!("STATIC"), w!(""), 0x80)?;
        create_child(window, instance, LAYOUT_STATUS, w!("STATIC"), w!(""), 0x80)?;
        let scroll = create_child(
            window,
            instance,
            SCROLL,
            w!("SCROLLBAR"),
            w!("Scroll page"),
            SBS_VERT as u32,
        )?;
        if SetWindowSubclass(scroll, Some(scroll_proc), 1, 0) == 0 {
            return Err(io::Error::other("could not set up the manager's scrollbar"));
        }

        size_initial_window(window);
        let small_icon = app_icon(16);
        if !small_icon.is_null() {
            SendMessageW(window, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        }
        update_fonts(window);
        sync(window);
        sync_update(window);
        Ok(window)
    }
}

fn create_child(
    window: HWND,
    instance: HINSTANCE,
    id: usize,
    class: PCWSTR,
    title: PCWSTR,
    style: u32,
) -> io::Result<HWND> {
    let control = unsafe {
        CreateWindowExW(
            0,
            class,
            title,
            WS_CHILD | style,
            0,
            0,
            0,
            0,
            window,
            id as HMENU,
            instance,
            null(),
        )
    };
    if control.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(control)
    }
}

pub fn request_show() -> bool {
    unsafe {
        let window = FindWindowW(CLASS, null());
        if window.is_null() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if process != 0 {
            AllowSetForegroundWindow(process);
        }
        PostMessageW(window, SHOW_MANAGER, 0, 0) != 0
    }
}

pub fn show(window: HWND) {
    unsafe {
        ShowWindow(
            window,
            if IsIconic(window) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(window);
    }
}

fn control(window: HWND, id: usize) -> HWND {
    unsafe { GetDlgItem(window, id as i32) }
}

fn label(window: HWND, id: usize, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { SetWindowTextW(control(window, id), wide.as_ptr()) };
}

fn mark(window: HWND, id: usize, checked: bool) {
    let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
    unsafe { SendMessageW(control(window, id), BM_SETCHECK, state as usize, 0) };
}

pub fn sync(window: HWND) {
    if window.is_null() {
        return;
    }
    let current = appearance::current();
    let dark = i32::from(!current.light);
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            std::mem::size_of_val(&dark) as u32,
        );
    }
    for (index, id) in NAV.into_iter().enumerate() {
        mark(window, id, PAGE.get().slot() == index);
    }
    for (index, id) in WIDGETS.into_iter().enumerate() {
        label(window, id, &editor_name(index));
        mark(window, id, visibility() & (1 << index) != 0);
    }
    mark(window, LIGHT, current.light);
    mark(window, DARK, !current.light);
    let percent = appearance::opacity_percent(current.opacity);
    unsafe {
        let opacity = control(window, OPACITY);
        SendMessageW(opacity, TBM_SETPOS, 1, percent as isize);
        InvalidateRect(opacity, null(), 0);
    }
    label(window, OPACITY_VALUE, &format!("{percent}%"));
    for (index, id) in [CLOCK_ONE, CLOCK_TWO].into_iter().enumerate() {
        label(
            window,
            id,
            &format!("Clock {}: {}", index + 1, world_clock::city(index)),
        );
    }
    label(
        window,
        LOCK,
        if layout_locked() {
            "Unlock layout"
        } else {
            "Lock layout"
        },
    );
    sync_editor(window);
    layout(window);
}

struct Geometry {
    frame: Frame,
    dpi: i32,
    scroll: i32,
}

fn window_dpi(window: HWND) -> i32 {
    (unsafe { GetDpiForWindow(window) }).max(96) as i32
}

impl Geometry {
    fn new(window: HWND) -> Self {
        let dpi = window_dpi(window);
        let mut rect = RECT::default();
        unsafe { GetClientRect(window, &mut rect) };
        let page = PAGE.get();
        let mut frame = Frame::new(
            rect.right * 96 / dpi,
            rect.bottom * 96 / dpi,
            page,
            visibility() != 0,
            PORTABLE.get(),
        );
        frame.widget_count = (0..WIDGETS.len())
            .filter(|&index| crate::clock::widget_exists(index))
            .count() as i32;
        let scroll = SCROLL_Y.get()[page.slot()].clamp(0, frame.max_scroll());
        Self { frame, dpi, scroll }
    }

    fn px(&self, value: i32) -> i32 {
        geometry::scale(value, self.dpi)
    }

    fn rect(&self, r: Rect, scrolling: bool) -> RECT {
        let offset = if scrolling { self.scroll } else { 0 };
        RECT {
            left: self.px(r.x),
            top: self.px(r.y - offset),
            right: self.px(r.right()),
            bottom: self.px(r.bottom() - offset),
        }
    }
}

fn work_area(window: HWND) -> Option<RECT> {
    monitor_work_area(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

fn monitor_work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcWork)
}

fn from_win32(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn size_initial_window(window: HWND) {
    if let Some(area) = work_area(window) {
        let dpi = window_dpi(window);
        let w = geometry::scale(924, dpi).min(area.right - area.left);
        let h = geometry::scale(640, dpi).min(area.bottom - area.top);
        unsafe {
            SetWindowPos(
                window,
                null_mut(),
                (area.left + area.right - w) / 2,
                (area.top + area.bottom - h) / 2,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }
}

fn body_control(frame: &Frame, page: Page, id: usize) -> Option<Rect> {
    match page {
        Page::Desktop => match id {
            ADD_WIDGET => Some(frame.add_widget()),
            PREVIOUS..=NEXT if visibility() & (1 << crate::media::INDEX) != 0 => {
                Some(frame.media_controls().segment((id - PREVIOUS) as i32, 3))
            }
            _ => WIDGETS
                .iter()
                .enumerate()
                .filter(|&(index, _)| crate::clock::widget_exists(index))
                .position(|(_, &widget)| widget == id)
                .map(|row| frame.widget(row as i32)),
        },
        Page::Layout => match id {
            LOCK => Some(frame.lock()),
            CLOCK_ONE | CLOCK_TWO => Some(frame.clocks().segment((id - CLOCK_ONE) as i32, 2)),
            SHOW_WIDGETS if visibility() == 0 => Some(frame.show_widgets()),
            _ if visibility() == 0 => None,
            PICK => Some(frame.editor().pick),
            LAYOUT_STATUS => Some(frame.layout_status()),
            UNDO => Some(frame.editor().undo),
            LEFT..=RIGHT => Some(frame.editor().arrows.segment((id - LEFT) as i32, 4)),
            _ => None,
        },
        Page::Settings => match id {
            LIGHT | DARK => Some(frame.choice_row(0).choices.segment((id - LIGHT) as i32, 2)),
            OPACITY => Some(frame.opacity_slider()),
            OPACITY_VALUE => Some(frame.opacity_value()),
            UPDATE => Some(frame.update().action),
            UPDATE_STATUS => Some(frame.update().title),
            UPDATE_DETAIL => Some(frame.update().detail),
            SHORTCUT if PORTABLE.get() => Some(frame.shortcut().action),
            _ => None,
        },
    }
}

fn place(window: HWND, id: usize, rect: Option<RECT>) {
    let hwnd = control(window, id);
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let visible = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if let Some(rect) = rect {
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if !visible {
                ShowWindow(hwnd, SW_SHOWNA);
            }
        } else if visible {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn store_scroll(value: i32) {
    let mut offsets = SCROLL_Y.get();
    offsets[PAGE.get().slot()] = value;
    SCROLL_Y.set(offsets);
}

fn layout(window: HWND) {
    let g = Geometry::new(window);
    let f = &g.frame;
    store_scroll(g.scroll);
    for (index, id) in NAV.into_iter().enumerate() {
        place(window, id, Some(g.rect(f.nav(index as i32), false)));
    }
    place(window, EXIT, Some(g.rect(f.quit(), false)));
    let page = PAGE.get();
    for id in WIDGETS.into_iter().chain(APPEARANCE).chain([
        ADD_WIDGET,
        PREVIOUS,
        PLAY_PAUSE,
        NEXT,
        LOCK,
        PICK,
        LEFT,
        UP,
        DOWN,
        RIGHT,
        UNDO,
        SHOW_WIDGETS,
        CLOCK_ONE,
        CLOCK_TWO,
        UPDATE,
        UPDATE_STATUS,
        UPDATE_DETAIL,
        SHORTCUT,
        LAYOUT_STATUS,
        OPACITY,
        OPACITY_VALUE,
    ]) {
        place(
            window,
            id,
            body_control(f, page, id).map(|r| g.rect(r, true)),
        );
    }
    let bar = (f.max_scroll() > 0).then(|| {
        g.rect(
            Rect::new(
                f.width - geometry::SCROLL_GUTTER,
                0,
                geometry::SCROLL_GUTTER,
                f.height,
            ),
            false,
        )
    });
    place(window, SCROLL, bar);
    if bar.is_some() {
        let info = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: f.total_height() - 1,
            nPage: f.height.max(1) as u32,
            nPos: g.scroll,
            nTrackPos: 0,
        };
        unsafe { SetScrollInfo(control(window, SCROLL), SB_CTL, &info, 1) };
    }
    repaint(window);
}

fn scroll_to(window: HWND, value: i32) {
    let g = Geometry::new(window);
    let next = value.clamp(0, g.frame.max_scroll());
    if g.scroll != next {
        layout_preview::cancel(window);
        store_scroll(next);
        layout(window);
    }
}

fn reveal(window: HWND, id: usize) {
    let g = Geometry::new(window);
    if let Some(rect) = body_control(&g.frame, PAGE.get(), id) {
        scroll_to(window, g.frame.reveal(g.scroll, rect));
    }
}

fn scrollbar(window: HWND, action: i32) {
    let g = Geometry::new(window);
    let step = (g.frame.height - CONTROL).max(CONTROL);
    let next = match action {
        SB_LINEUP => g.scroll - 32,
        SB_LINEDOWN => g.scroll + 32,
        SB_PAGEUP => g.scroll - step,
        SB_PAGEDOWN => g.scroll + step,
        SB_TOP => 0,
        SB_BOTTOM => g.frame.max_scroll(),
        SB_THUMBTRACK | SB_THUMBPOSITION => {
            let mut info = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_TRACKPOS,
                ..Default::default()
            };
            if unsafe { GetScrollInfo(control(window, SCROLL), SB_CTL, &mut info) } == 0 {
                return;
            }
            info.nTrackPos
        }
        _ => return,
    };
    scroll_to(window, next);
}

fn update_fonts(window: HWND) {
    let dpi = window_dpi(window);
    let mut fonts = STATUS_FONTS.get();
    for (index, (id, size, weight)) in [
        (UPDATE_STATUS, HEADING, FW_SEMIBOLD),
        (UPDATE_DETAIL, BODY, FW_NORMAL),
        (LAYOUT_STATUS, BODY, FW_NORMAL),
        (OPACITY_VALUE, BODY, FW_SEMIBOLD),
    ]
    .into_iter()
    .enumerate()
    {
        let font = controls::font(geometry::scale(size, dpi), weight as i32);
        if !font.is_null() {
            unsafe {
                SendMessageW(control(window, id), WM_SETFONT, font as usize, 1);
                if !fonts[index].is_null() {
                    DeleteObject(fonts[index]);
                }
            }
            fonts[index] = font;
        }
    }
    STATUS_FONTS.set(fonts);
}

fn client_point(value: LPARAM) -> POINT {
    POINT {
        x: (value as u16 as i16) as i32,
        y: ((value >> 16) as u16 as i16) as i32,
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        SHOW_MANAGER => show(window),
        WM_CLOSE => unsafe {
            ShowWindow(window, SW_HIDE);
        },
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN if PAGE.get() == Page::Layout && visibility() != 0 => {
            let g = Geometry::new(window);
            if layout_preview::begin(
                window,
                g.rect(g.frame.canvas(), true),
                g.dpi,
                client_point(lparam),
            ) {
                sync_editor(window);
            }
        }
        WM_LBUTTONUP if layout_preview::moving() => {
            let g = Geometry::new(window);
            if let Some(index) = layout_preview::finish(
                window,
                g.rect(g.frame.canvas(), true),
                g.dpi,
                client_point(lparam),
            ) {
                moved(window, index, false);
            }
        }
        WM_MOUSEMOVE if layout_preview::moving() => {
            layout_preview::motion(window, client_point(lparam))
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => layout_preview::cancel(window),
        WM_SIZE if wparam as u32 != SIZE_MINIMIZED => {
            layout_preview::cancel(window);
            layout(window);
        }
        WM_GETMINMAXINFO => {
            if let Some(area) = work_area(window) {
                let (x, y) = geometry::minimum_track(
                    area.right - area.left,
                    area.bottom - area.top,
                    window_dpi(window),
                );
                unsafe { (*(lparam as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y } };
            }
        }
        WM_DPICHANGED => unsafe {
            layout_preview::cancel(window);
            let bounds = &*(lparam as *const RECT);
            let suggested = from_win32(*bounds);
            let monitor = MonitorFromRect(bounds, MONITOR_DEFAULTTONEAREST);
            let placed = monitor_work_area(monitor).map_or(suggested, |area| {
                geometry::fit_to_work_area(suggested, from_win32(area))
            });
            SetWindowPos(
                window,
                null_mut(),
                placed.x,
                placed.y,
                placed.w,
                placed.h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            update_fonts(window);
            layout(window);
        },
        WM_VSCROLL if lparam as HWND == control(window, SCROLL) => {
            scrollbar(window, wparam as u16 as i32)
        }
        WM_HSCROLL if lparam as HWND == control(window, OPACITY) => {
            opacity_changed(window, wparam & 0xffff == TB_THUMBTRACK);
        }
        WM_MOUSEWHEEL => {
            let delta = (wparam >> 16) as u16 as i16 as i32 + WHEEL_REMAINDER.get();
            WHEEL_REMAINDER.set(delta % 120);
            scroll_to(window, Geometry::new(window).scroll - (delta / 120) * 48);
        }
        WM_CTLCOLORSTATIC => unsafe {
            let dc = wparam as HDC;
            let style = Style::current();
            let tone = UPDATE_PANEL.with(|panel| panel.borrow().view().tone);
            let id = GetDlgCtrlID(lparam as HWND) as usize;
            let color = if id == UPDATE_STATUS {
                style.status(tone)
            } else if id == OPACITY_VALUE {
                style.palette.text
            } else {
                style.palette.muted
            };
            let background = if id == LAYOUT_STATUS {
                style.palette.background
            } else {
                style.palette.surface
            };
            SetTextColor(dc, color);
            SetBkColor(dc, background);
            SetDCBrushColor(dc, background);
            return GetStockObject(DC_BRUSH) as LRESULT;
        },
        WM_TIMER if wparam == UPDATE_TIMER => {
            if UPDATE_PANEL.with(|panel| panel.borrow_mut().poll()) {
                sync_update(window);
            }
        }
        WM_COMMAND => {
            let id = wparam & 0xffff;
            match ((wparam >> 16) & 0xffff) as u32 {
                BN_SETFOCUS => reveal(window, id),
                BN_CLICKED => activate(window, id),
                _ => {}
            }
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

fn activate(window: HWND, id: usize) {
    if let Some(index) = WIDGETS.iter().position(|&widget| widget == id) {
        toggle_widget(index);
        return;
    }
    match id {
        DESKTOP | SHOW_WIDGETS => switch_page(window, Page::Desktop),
        LAYOUT => switch_page(window, Page::Layout),
        SETTINGS => switch_page(window, Page::Settings),
        LOCK => {
            layout_preview::cancel(window);
            toggle_layout_lock();
        }
        PICK => choose_widget(window),
        ADD_WIDGET => widget_library(window),
        PREVIOUS => crate::media::send(crate::media::Action::Previous),
        PLAY_PAUSE => crate::media::send(crate::media::Action::Toggle),
        NEXT => crate::media::send(crate::media::Action::Next),
        LEFT..=RIGHT => nudge(window, id, false),
        UNDO => undo(window),
        CLOCK_ONE | CLOCK_TWO => {
            match world_clock::choose(window, control(window, id), id - CLOCK_ONE) {
                Ok(true) => {
                    crate::clock::update_clock_names();
                    sync(window);
                }
                Ok(false) => {}
                Err(error) => {
                    crate::clock::show_error("Could not save the clock time zone.", &error)
                }
            }
        }
        LIGHT | DARK => change_appearance(appearance::Appearance {
            light: id == LIGHT,
            ..appearance::current()
        }),
        UPDATE => {
            let release = UPDATE_PANEL.with(|panel| panel.borrow().release());
            let opened = release.as_ref().map(|version| open_page(window, version));
            UPDATE_PANEL.with(|panel| panel.borrow_mut().activate(opened));
            sync_update(window);
        }
        SHORTCUT => match crate::shortcut::create() {
            Ok(()) => label(window, SHORTCUT, "Shortcut created"),
            Err(_) => unsafe {
                MessageBoxW(
                    window,
                    w!(
                        "Couldn’t save a Start shortcut. Check that your Start menu folder is writable, then try again."
                    ),
                    w!("DeskTiles"),
                    MB_OK | MB_ICONWARNING,
                );
            },
        },
        EXIT => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

fn opacity_changed(window: HWND, tracking: bool) {
    let percent = unsafe { SendMessageW(control(window, OPACITY), TBM_GETPOS, 0, 0) } as i32;
    let percent = percent.clamp(
        appearance::MIN_OPACITY_PERCENT,
        appearance::MAX_OPACITY_PERCENT,
    );
    let opacity = appearance::opacity_alpha(percent);
    if tracking {
        preview_opacity(opacity);
        label(window, OPACITY_VALUE, &format!("{percent}%"));
        return;
    }
    crate::clock::commit_opacity(opacity);
    let saved = appearance::opacity_percent(appearance::current().opacity);
    if saved != percent {
        unsafe { SendMessageW(control(window, OPACITY), TBM_SETPOS, 1, saved as isize) };
    }
    label(window, OPACITY_VALUE, &format!("{saved}%"));
}

fn key_action(window: HWND, id: usize, key: u16, run: bool) -> bool {
    let page = PAGE.get();
    if matches!(key, VK_PRIOR | VK_NEXT) {
        if run {
            scrollbar(
                window,
                if key == VK_PRIOR {
                    SB_PAGEUP
                } else {
                    SB_PAGEDOWN
                },
            );
        }
        return true;
    }
    if page != Page::Layout {
        return false;
    }
    if key == VK_ESCAPE && layout_preview::moving() {
        if run {
            layout_preview::cancel(window);
        }
        return true;
    }
    if key == u16::from(b'Z') && unsafe { GetKeyState(VK_CONTROL as i32) } < 0 {
        if run {
            undo(window);
        }
        return true;
    }
    let direction = match key {
        VK_LEFT => LEFT,
        VK_UP => UP,
        VK_DOWN => DOWN,
        VK_RIGHT => RIGHT,
        _ => return false,
    };
    if id == PICK || MOVE_BUTTONS.contains(&id) {
        if run {
            nudge(
                window,
                direction,
                unsafe { GetKeyState(VK_SHIFT as i32) } < 0,
            );
        }
        return true;
    }
    false
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    id: usize,
) -> LRESULT {
    let parent = unsafe { GetParent(hwnd) };
    match message {
        WM_PAINT => {
            buffered_paint(hwnd, |dc, client| {
                paint_button(parent, hwnd, id, dc, client)
            });
            return 0;
        }
        WM_PRINTCLIENT => {
            let mut bounds = RECT::default();
            unsafe { GetClientRect(hwnd, &mut bounds) };
            paint_button(parent, hwnd, id, wparam as HDC, bounds);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_GETDLGCODE => {
            let base = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            if lparam != 0 && key_action(parent, id, wparam as u16, false) {
                return base | DLGC_WANTMESSAGE as isize;
            }
            return base;
        }
        WM_KEYDOWN if key_action(parent, id, wparam as u16, true) => return 0,
        WM_MOUSEWHEEL => return unsafe { SendMessageW(parent, message, wparam, lparam) },
        WM_MOUSEMOVE if HOVER.get() != hwnd => unsafe {
            let previous = HOVER.replace(hwnd);
            if !previous.is_null() {
                InvalidateRect(previous, null(), 0);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            InvalidateRect(hwnd, null(), 0);
        },
        WM_MOUSELEAVE | WM_NCDESTROY => unsafe {
            if HOVER.get() == hwnd {
                HOVER.set(null_mut());
            }
            if message == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(button_proc), subclass);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
        },
        WM_LBUTTONDOWN => POINTER_FOCUS.set(hwnd),
        WM_KEYDOWN => {
            if POINTER_FOCUS.with(|pointer| pointer.get() == hwnd) {
                POINTER_FOCUS.set(null_mut());
            }
        }
        WM_SETFOCUS => {
            POINTER_FOCUS.set(if unsafe { GetKeyState(VK_LBUTTON as i32) } < 0 {
                hwnd
            } else {
                null_mut()
            });
        }
        WM_KILLFOCUS if POINTER_FOCUS.with(|pointer| pointer.get() == hwnd) => {
            POINTER_FOCUS.set(null_mut());
        }
        _ => {}
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(
        message,
        WM_ENABLE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_SETTEXT
            | BM_SETCHECK
            | BM_SETSTATE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_CAPTURECHANGED
    ) {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
    result
}

unsafe extern "system" fn scroll_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_PAINT => {
            buffered_paint(hwnd, |dc, bounds| paint_scroll(hwnd, dc, bounds));
            return 0;
        }
        WM_PRINTCLIENT => {
            let mut rect = RECT::default();
            unsafe { GetClientRect(hwnd, &mut rect) };
            paint_scroll(hwnd, wparam as HDC, rect);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(scroll_proc), subclass);
        },
        _ => {}
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(
        message,
        SBM_SETSCROLLINFO | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_TIMER | WM_MOUSEMOVE
    ) {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
    result
}

fn paint_scroll(hwnd: HWND, dc: HDC, bounds: RECT) {
    let mut info = SCROLLBARINFO {
        cbSize: std::mem::size_of::<SCROLLBARINFO>() as u32,
        ..Default::default()
    };
    let found = unsafe { GetScrollBarInfo(hwnd, OBJID_CLIENT, &mut info) != 0 };
    controls::scrollbar(dc, bounds, window_dpi(hwnd), found.then_some(info));
}

fn paint_slider(hwnd: HWND, dc: HDC, bounds: RECT) {
    let percent = unsafe { SendMessageW(hwnd, TBM_GETPOS, 0, 0) } as i32;
    let focused =
        unsafe { GetFocus() } == hwnd && POINTER_FOCUS.with(|pointer| pointer.get() != hwnd);
    controls::slider(
        dc,
        bounds,
        window_dpi(hwnd),
        &Style::current(),
        percent,
        focused,
    );
}

unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_PAINT => {
            buffered_paint(hwnd, |dc, bounds| paint_slider(hwnd, dc, bounds));
            return 0;
        }
        WM_PRINTCLIENT => {
            let mut bounds = RECT::default();
            unsafe { GetClientRect(hwnd, &mut bounds) };
            paint_slider(hwnd, wparam as HDC, bounds);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => POINTER_FOCUS.set(hwnd),
        WM_KEYDOWN => POINTER_FOCUS.set(null_mut()),
        WM_SETFOCUS => {
            POINTER_FOCUS.set(if unsafe { GetKeyState(VK_LBUTTON as i32) } < 0 {
                hwnd
            } else {
                null_mut()
            });
            reveal(unsafe { GetParent(hwnd) }, OPACITY);
        }
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(slider_proc), subclass);
        },
        _ => {}
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(
        message,
        WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_MOUSEMOVE
            | WM_KEYDOWN
            | WM_KEYUP
            | TBM_SETPOS
    ) {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
    result
}

fn repaint(window: HWND) {
    unsafe { RedrawWindow(window, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN) };
}

pub fn refresh_layout(window: HWND) {
    if !window.is_null() && PAGE.get() == Page::Layout {
        layout_preview::refresh(window);
    }
}

fn switch_page(window: HWND, page: Page) {
    if PAGE.get() == page {
        return;
    }
    layout_preview::cancel(window);
    PAGE.set(page);
    WHEEL_REMAINDER.set(0);
    for (index, id) in NAV.into_iter().enumerate() {
        mark(window, id, index == page.slot());
    }
    layout(window);
    unsafe {
        SetFocus(control(window, NAV[page.slot()]));
    }
}

fn editor_name(index: usize) -> String {
    if index < 2 {
        format!("Clock {}: {}", index + 1, world_clock::city(index))
    } else {
        widget_name(index)
    }
}

fn sync_editor(window: HWND) {
    let selected = layout_preview::selected();
    let name = selected.map_or_else(
        || "Choose widget to move".to_owned(),
        |index| format!("Choose widget to move: {}", editor_name(index)),
    );
    label(window, PICK, &name);
    label(
        window,
        LAYOUT_STATUS,
        if layout_locked() {
            "Unlock layout to drag widgets or move them with the keyboard."
        } else {
            "Select a widget, then use the arrow keys or the move buttons. Hold Shift to move farther."
        },
    );
    let enabled = selected.is_some() && !layout_locked();
    unsafe {
        EnableWindow(control(window, PICK), i32::from(selected.is_some()));
        for id in MOVE_BUTTONS {
            EnableWindow(control(window, id), i32::from(enabled));
        }
        EnableWindow(control(window, UNDO), i32::from(layout_preview::can_undo()));
    }
}

fn widget_library(window: HWND) {
    use crate::clock::{self, ExtraWidget};
    const SYSTEM: usize = world_clock::CITY_COUNT + 1;
    const REMOVE: usize = SYSTEM + 1;
    let command = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let flag = if clock::widget_slot_available() {
            MF_ENABLED
        } else {
            MF_GRAYED
        };
        let clocks = CreatePopupMenu();
        if !clocks.is_null() {
            for zone in 0..world_clock::CITY_COUNT {
                let label: Vec<u16> = world_clock::zone_city(zone)
                    .encode_utf16()
                    .chain([0])
                    .collect();
                AppendMenuW(clocks, MF_STRING, zone + 1, label.as_ptr());
            }
            if AppendMenuW(menu, MF_POPUP | flag, clocks as usize, w!("Clock")) == 0 {
                DestroyMenu(clocks);
            }
        }
        AppendMenuW(menu, MF_STRING | flag, SYSTEM, w!("System resources"));
        if (clock::BUILTIN_COUNT..clock::WIDGET_COUNT).any(clock::widget_exists) {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        for index in
            (clock::BUILTIN_COUNT..clock::WIDGET_COUNT).filter(|&index| clock::widget_exists(index))
        {
            let label: Vec<u16> = format!("Remove {}", widget_name(index))
                .encode_utf16()
                .chain([0])
                .collect();
            AppendMenuW(menu, MF_STRING, REMOVE + index, label.as_ptr());
        }
        let mut anchor = RECT::default();
        GetWindowRect(control(window, ADD_WIDGET), &mut anchor);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            anchor.left,
            anchor.bottom,
            0,
            window,
            null(),
        );
        DestroyMenu(menu);
        command as usize
    };
    let result = match command {
        SYSTEM => clock::add_widget(ExtraWidget::System),
        1..=world_clock::CITY_COUNT => clock::add_widget(ExtraWidget::Clock(command - 1)),
        command if command >= REMOVE => {
            layout_preview::cancel(window);
            layout_preview::forget(command - REMOVE);
            clock::remove_widget(command - REMOVE)
        }
        _ => return,
    };
    if let Err(error) = result {
        clock::show_error("Could not change the widget library.", &error);
    }
    sync(window);
}

fn choose_widget(window: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let selected = layout_preview::selected();
        for index in 0..WIDGETS.len() {
            if visibility() & (1 << index) == 0 {
                continue;
            }
            let wide: Vec<u16> = editor_name(index).encode_utf16().chain([0]).collect();
            AppendMenuW(
                menu,
                MF_STRING
                    | if selected == Some(index) {
                        MF_CHECKED
                    } else {
                        0
                    },
                index + 1,
                wide.as_ptr(),
            );
        }
        let mut anchor = RECT::default();
        GetWindowRect(control(window, PICK), &mut anchor);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            anchor.left,
            anchor.bottom,
            0,
            window,
            null(),
        );
        DestroyMenu(menu);
        if (1..=WIDGETS.len() as i32).contains(&chosen) {
            layout_preview::select(chosen as usize - 1);
            sync_editor(window);
            repaint(window);
        }
    }
}

fn nudge(window: HWND, id: usize, far: bool) {
    if layout_locked() {
        return;
    }
    let step = geometry::scale(if far { 32 } else { 8 }, window_dpi(window));
    let (dx, dy) = match id {
        LEFT => (-step, 0),
        UP => (0, -step),
        DOWN => (0, step),
        RIGHT => (step, 0),
        _ => return,
    };
    if let Some(index) = layout_preview::nudge(dx, dy) {
        moved(window, index, false);
    }
}

fn undo(window: HWND) {
    if let Some(index) = layout_preview::undo() {
        moved(window, index, true);
    }
}

fn moved(window: HWND, index: usize, undone: bool) {
    let status = control(window, LAYOUT_STATUS);
    let previous = text_of(status);
    sync_editor(window);
    if undone {
        unsafe {
            SetFocus(control(window, PICK));
        }
    }
    let title = if undone {
        format!("Move undone: {}.", editor_name(index))
    } else {
        format!("Moved {}. Use Undo move to restore it.", editor_name(index))
    };
    label(window, LAYOUT_STATUS, &title);
    if previous != title {
        unsafe {
            NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, status, OBJID_CLIENT, 0);
        }
    }
    repaint(window);
}

fn open_page(window: HWND, version: &semver::Version) -> bool {
    let url: Vec<u16> = crate::update::release_url(version)
        .encode_utf16()
        .chain([0])
        .collect();
    (unsafe {
        ShellExecuteW(
            window,
            w!("open"),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize)
        > 32
}

fn text_of(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize;
    let mut text = vec![0_u16; len + 1];
    let read =
        unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&text[..read])
}

fn sync_update(window: HWND) {
    let v = UPDATE_PANEL.with(|panel| panel.borrow().view());
    let status = control(window, UPDATE_STATUS);
    let button = control(window, UPDATE);
    let title_changed = text_of(status) != v.title;
    label(window, UPDATE_STATUS, &v.title);
    label(window, UPDATE_DETAIL, &v.detail);
    label(window, UPDATE, v.action.label());
    let busy = v.action == Action::Busy;
    unsafe {
        if busy {
            if IsWindowEnabled(button) != 0 {
                UPDATE_HAD_FOCUS.set(GetFocus() == button);
                EnableWindow(button, 0);
                if SetTimer(window, UPDATE_TIMER, 120, None) == 0 {
                    UPDATE_PANEL.with(|panel| {
                        *panel.borrow_mut() = Panel::Failed {
                            problem: updates::Problem::Worker(crate::update::Failure::Interrupted),
                            retry: None,
                        }
                    });
                    sync_update(window);
                    return;
                }
            }
        } else {
            KillTimer(window, UPDATE_TIMER);
            EnableWindow(button, 1);
            let focused = GetFocus();
            if UPDATE_HAD_FOCUS.replace(false)
                && PAGE.get() == Page::Settings
                && (focused.is_null() || focused == window)
            {
                SetFocus(button);
            }
        }
        if PAGE.get() == Page::Settings && title_changed {
            NotifyWinEvent(
                if matches!(v.tone, Tone::Warning) {
                    EVENT_SYSTEM_ALERT
                } else {
                    EVENT_OBJECT_NAMECHANGE
                },
                status,
                OBJID_CLIENT,
                0,
            );
        }
        let g = Geometry::new(window);
        let bounds = g.frame.update().bounds;
        let heading = g.frame.update_heading();
        InvalidateRect(
            window,
            &g.rect(
                Rect::new(bounds.x, heading.y, bounds.w, bounds.bottom() - heading.y),
                true,
            ),
            0,
        );
    }
}

fn paint_button(window: HWND, hwnd: HWND, id: usize, dc: HDC, bounds: RECT) {
    let g = Geometry::new(window);
    let style = Style::current();
    let action = UPDATE_PANEL.with(|panel| panel.borrow().action());
    let (enabled, focused, pressed, selected) = unsafe {
        (
            IsWindowEnabled(hwnd) != 0,
            GetFocus() == hwnd && POINTER_FOCUS.with(|pointer| pointer.get() != hwnd),
            SendMessageW(hwnd, BM_GETSTATE, 0, 0) as u32 & BST_PUSHED != 0,
            SendMessageW(hwnd, BM_GETCHECK, 0, 0) as u32 == BST_CHECKED,
        )
    };
    let state = controls::State {
        enabled,
        focused,
        pressed,
        selected,
        hovered: HOVER.get() == hwnd,
    };
    if let Some(index) = WIDGETS.iter().position(|&widget| widget == id) {
        controls::widget(
            dc,
            bounds,
            g.dpi,
            &style,
            state,
            crate::clock::widget_icon(index),
            &widget_name(index),
        );
        return;
    }
    let symbol = match id {
        DESKTOP => Some(Symbol::Desktop),
        LAYOUT => Some(Symbol::Layout),
        SETTINGS => Some(Symbol::Settings),
        EXIT => Some(Symbol::Quit),
        LIGHT => Some(Symbol::Light),
        DARK => Some(Symbol::Dark),
        CLOCK_ONE | CLOCK_TWO => Some(Symbol::Clock),
        SHORTCUT => Some(Symbol::Pin),
        PICK => Some(Symbol::Layout),
        UNDO => Some(Symbol::Undo),
        SHOW_WIDGETS => Some(Symbol::Desktop),
        LEFT => Some(Symbol::Left),
        UP => Some(Symbol::Up),
        DOWN => Some(Symbol::Down),
        RIGHT => Some(Symbol::Right),
        UPDATE => match action {
            Action::Check | Action::RetryCheck => Some(Symbol::Refresh),
            Action::Install | Action::RetryDownload => Some(Symbol::Download),
            Action::Open => Some(Symbol::Open),
            Action::Busy => None,
        },
        _ => None,
    };
    let title = match id {
        LIGHT => "Light".into(),
        DARK => "Dark".into(),
        EXIT if g.frame.compact => "Quit".into(),
        PICK => layout_preview::selected().map_or_else(|| "Select widget".to_owned(), editor_name),
        UNDO => "Undo move".into(),
        SHORTCUT if text_of(hwnd) != "Shortcut created" => "Create shortcut".into(),
        LEFT..=RIGHT => String::new(),
        _ => text_of(hwnd),
    };
    let role = if NAV.contains(&id) || id == EXIT {
        controls::Role::Rail {
            stacked: g.frame.compact,
        }
    } else if APPEARANCE.contains(&id) {
        controls::Role::Choice
    } else if id == UPDATE || id == SHOW_WIDGETS {
        controls::Role::Primary
    } else {
        controls::Role::Secondary
    };
    controls::button(
        dc,
        bounds,
        g.dpi,
        &style,
        state,
        controls::Button {
            title: &title,
            symbol,
            role,
            menu: matches!(id, PICK | CLOCK_ONE | CLOCK_TWO),
            lock: (id == LOCK).then(layout_locked),
        },
    );
}

fn paint(window: HWND) {
    let g = Geometry::new(window);
    let frame = &g.frame;
    let style = Style::current();
    let p = &style.palette;
    let view = UPDATE_PANEL.with(|panel| panel.borrow().view());
    buffered_paint(window, |dc, client| {
        let heading = |x, y, size, value: &str| {
            draw_display(dc, g.px(x), g.px(y - g.scroll), g.px(size), p.text, value)
        };
        let text = |rect: Rect, value: &str| {
            controls::wrapped(dc, g.rect(rect, true), g.px(BODY), p.muted, value)
        };
        let panel = |rect| rounded_surface(dc, g.rect(rect, true), g.px(RADIUS), p.surface, p.edge);

        fill(dc, &client, p.background);
        fill(
            dc,
            &g.rect(Rect::new(0, 0, frame.rail, frame.height), false),
            p.sidebar,
        );
        fill(
            dc,
            &g.rect(Rect::new(frame.rail - 1, 0, 1, frame.height), false),
            p.edge,
        );
        unsafe { SetBkMode(dc, TRANSPARENT as i32) };
        let brand_x = if frame.compact {
            (frame.rail - 28) / 2
        } else {
            INSET
        };
        let icon = unsafe { GetClassLongPtrW(window, GCLP_HICON) as HICON };
        if !icon.is_null() {
            unsafe {
                DrawIconEx(
                    dc,
                    g.px(brand_x),
                    g.px(INSET),
                    icon,
                    g.px(28),
                    g.px(28),
                    0,
                    null_mut(),
                    DI_NORMAL,
                )
            };
        }
        if !frame.compact {
            draw_display(dc, g.px(54), g.px(19), g.px(HEADING), p.text, "DeskTiles");
        }
        if frame.height >= 280 {
            draw_text(
                dc,
                g.px(12),
                g.px(frame.height - 24),
                g.px(SMALL),
                p.muted,
                concat!("v", env!("CARGO_PKG_VERSION")),
            );
        }

        let x = frame.content.x;
        let heading_top = frame.heading().y;
        match PAGE.get() {
            Page::Desktop => {
                heading(x, heading_top, TITLE, "Desktop");
                let section = frame.widgets_heading();
                heading(x, section.y, HEADING, "Widgets on desktop");
                panel(frame.widgets());
            }
            Page::Layout => {
                heading(x, heading_top, TITLE, "Layout");
                if visibility() == 0 {
                    let r = frame.canvas();
                    panel(r);
                    heading(r.x + INSET, r.y + INSET, HEADING, "No widgets shown");
                    text(
                        Rect::new(r.x + INSET, r.y + 40, r.w - 2 * INSET, 36),
                        "Turn on a widget to arrange it here.",
                    );
                } else {
                    layout_preview::paint(dc, g.rect(frame.canvas(), true), g.dpi, p, style.accent);
                }
                let clocks = frame.clocks_heading();
                heading(x, clocks.y, HEADING, "Clock time zones");
            }
            Page::Settings => {
                heading(x, heading_top, TITLE, "Settings");
                let appearance = frame.appearance_heading();
                heading(x, appearance.y, HEADING, "Appearance");
                panel(frame.appearance());
                for (i, title) in ["Theme", "Widget opacity"].into_iter().enumerate() {
                    let row = frame.choice_row(i as i32);
                    heading(row.label.x, row.label.y, HEADING, title);
                    if i != 0 {
                        text(
                            Rect::new(row.label.x, row.label.y + 20, row.label.w, 18),
                            "Only the background fades",
                        );
                        fill(
                            dc,
                            &g.rect(
                                Rect::new(row.label.x, row.bounds.y, row.bounds.w - 2 * INSET, 1),
                                true,
                            ),
                            p.edge,
                        );
                    }
                }

                let update = frame.update();
                let update_heading = frame.update_heading();
                draw_symbol(
                    dc,
                    g.rect(Rect::new(x, update_heading.y + 4, ICON, HEADING + 4), true),
                    g.px(ICON),
                    match view.tone {
                        Tone::Neutral => Symbol::Download,
                        Tone::Good => Symbol::Check,
                        Tone::Warning => Symbol::Warning,
                    },
                    if matches!(view.tone, Tone::Neutral) {
                        p.muted
                    } else {
                        style.status(view.tone)
                    },
                );
                heading(
                    x + ICON + GAP,
                    update_heading.y,
                    HEADING,
                    "Software updates",
                );
                panel(update.bounds);
                if let Some(percent) = view.percent {
                    let r = update.meter;
                    rounded_surface(dc, g.rect(r, true), g.px(6), p.edge, p.edge);
                    if percent != 0 {
                        rounded_surface(
                            dc,
                            g.rect(
                                Rect::new(r.x, r.y, r.w * i32::from(percent) / 100, r.h),
                                true,
                            ),
                            g.px(6),
                            style.accent,
                            style.accent,
                        );
                    }
                }
                if PORTABLE.get() {
                    let row = frame.shortcut();
                    panel(row.bounds);
                    heading(row.title.x, row.title.y, HEADING, "Start menu");
                }
            }
        }
    });
}
