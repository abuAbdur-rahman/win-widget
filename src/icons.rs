use windows_sys::Win32::Foundation::{COLORREF, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, HICON, LR_DEFAULTCOLOR,
};
use windows_sys::w;

const ICO: &[u8] = include_bytes!("../assets/desktiles.ico");

#[repr(C, align(4))]
struct IconBytes {
    padding: [u8; 2],
    file: [u8; ICO.len()],
}

static APP_ICON: IconBytes = IconBytes {
    padding: [0; 2],
    file: *include_bytes!("../assets/desktiles.ico"),
};

pub fn app_icon(size: i32) -> HICON {
    // The single image starts at byte 22. Padding aligns the resource for Win32.
    let icon = &APP_ICON.file[22..];
    unsafe {
        CreateIconFromResourceEx(
            icon.as_ptr(),
            icon.len() as u32,
            1,
            0x0003_0000,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
}

#[derive(Clone, Copy)]
pub enum Symbol {
    Desktop,
    Layout,
    Settings,
    Light,
    Dark,
    Clock,
    ChevronDown,
    Left,
    Up,
    Down,
    Right,
    Undo,
    Refresh,
    Download,
    Open,
    Quit,
    Pin,
    Check,
    Warning,
}

pub fn draw_symbol(dc: HDC, mut bounds: RECT, size: i32, symbol: Symbol, color: COLORREF) {
    // Segoe MDL2 Assets is the built-in Windows icon font; these are documented glyph IDs.
    let code = match symbol {
        Symbol::Desktop => 0xE8A9,
        Symbol::Layout => 0xE737,
        Symbol::Settings => 0xE713,
        Symbol::Light => 0xE706,
        Symbol::Dark => 0xE708,
        Symbol::Clock => 0xE823,
        Symbol::ChevronDown => 0xE70D,
        Symbol::Left => 0xE72B,
        Symbol::Up => 0xE74A,
        Symbol::Down => 0xE74B,
        Symbol::Right => 0xE72A,
        Symbol::Undo => 0xE7A7,
        Symbol::Refresh => 0xE72C,
        Symbol::Download => 0xE896,
        Symbol::Open => 0xE8A7,
        Symbol::Quit => 0xE7E8,
        Symbol::Pin => 0xE718,
        Symbol::Check => 0xE73E,
        Symbol::Warning => 0xE7BA,
    };
    unsafe {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            DEFAULT_PITCH as u32,
            w!("Segoe MDL2 Assets"),
        );
        if !font.is_null() {
            let previous = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, color);
            DrawTextW(
                dc,
                &code,
                1,
                &mut bounds,
                DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
            );
            SelectObject(dc, previous);
            DeleteObject(font);
        }
    }
}

pub fn draw_widget_icon(dc: HDC, index: usize, x: i32, y: i32, size: i32, color: COLORREF) {
    let point = |px, py| POINT {
        x: x + px * size / 24,
        y: y + py * size / 24,
    };
    let line = |coordinates: &[(i32, i32)]| {
        let mut points = [POINT::default(); 3];
        for ((px, py), target) in coordinates.iter().zip(&mut points) {
            *target = point(*px, *py);
        }
        unsafe { Polyline(dc, points.as_ptr(), coordinates.len() as i32) };
    };
    unsafe {
        let pen = CreatePen(PS_SOLID, (size / 12).max(1), color);
        if pen.is_null() {
            return;
        }
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        let start = point(3, 3);
        let end = point(22, 22);
        match index {
            0 => {
                Ellipse(dc, start.x, start.y, end.x, end.y);
                line(&[(12, 7), (12, 12), (16, 14)]);
            }
            1 => {
                Ellipse(dc, start.x, start.y, end.x, end.y);
                let west = point(8, 3);
                let east = point(17, 22);
                Ellipse(dc, west.x, west.y, east.x, east.y);
                line(&[(3, 12), (21, 12)]);
            }
            4 => {
                line(&[(3, 17), (3, 7)]);
                line(&[(3, 17), (21, 17)]);
                line(&[(6, 13), (10, 9), (13, 12)]);
                line(&[(13, 12), (19, 6)]);
            }
            3 => {
                let low = point(5, 15);
                let high = point(15, 12);
                let bottom_left = point(12, 22);
                let bottom_right = point(22, 19);
                Ellipse(dc, low.x, low.y, bottom_left.x, bottom_left.y);
                Ellipse(dc, high.x, high.y, bottom_right.x, bottom_right.y);
                line(&[(11, 18), (11, 6), (21, 3)]);
                line(&[(21, 3), (21, 15)]);
            }
            _ => {
                let top = point(3, 5);
                RoundRect(
                    dc,
                    top.x,
                    top.y,
                    end.x,
                    end.y,
                    (size / 6).max(1),
                    (size / 6).max(1),
                );
                line(&[(8, 2), (8, 8)]);
                line(&[(17, 2), (17, 8)]);
                line(&[(4, 11), (21, 11)]);
                line(&[(8, 16), (12, 16)]);
            }
        }
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

pub fn rounded_surface(
    dc: HDC,
    bounds: windows_sys::Win32::Foundation::RECT,
    diameter: i32,
    fill: COLORREF,
    edge: COLORREF,
) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, edge);
        let brush = CreateSolidBrush(fill);
        if !pen.is_null() && !brush.is_null() {
            let old_pen = SelectObject(dc, pen);
            let old_brush = SelectObject(dc, brush);
            RoundRect(
                dc,
                bounds.left,
                bounds.top,
                bounds.right,
                bounds.bottom,
                diameter,
                diameter,
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
        if !pen.is_null() {
            DeleteObject(pen);
        }
    }
}

pub fn rounded_outline(
    dc: HDC,
    bounds: windows_sys::Win32::Foundation::RECT,
    diameter: i32,
    color: COLORREF,
    width: i32,
) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), color);
        if pen.is_null() {
            return;
        }
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        RoundRect(
            dc,
            bounds.left,
            bounds.top,
            bounds.right,
            bounds.bottom,
            diameter,
            diameter,
        );
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

pub fn draw_lock(
    dc: HDC,
    x: i32,
    y: i32,
    size: i32,
    color: COLORREF,
    cutout: COLORREF,
    locked: bool,
) {
    use windows_sys::Win32::Foundation::RECT;

    let n = |value| value * size / 24;
    let bounds = |left, top, right, bottom| RECT {
        left: x + n(left),
        top: y + n(top),
        right: x + n(right),
        bottom: y + n(bottom),
    };
    unsafe {
        let pen = CreatePen(PS_SOLID, n(2).max(1), color);
        if pen.is_null() {
            return;
        }
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        let left = if locked { 7 } else { 9 };
        let shackle = bounds(left, 2, left + 10, 14);
        Arc(
            dc,
            shackle.left,
            shackle.top,
            shackle.right,
            shackle.bottom,
            shackle.right,
            y + n(8),
            shackle.left,
            y + n(8),
        );
        MoveToEx(dc, shackle.left, y + n(8), std::ptr::null_mut());
        LineTo(dc, shackle.left, y + n(if locked { 13 } else { 10 }));
        MoveToEx(dc, shackle.right - 1, y + n(8), std::ptr::null_mut());
        LineTo(dc, shackle.right - 1, y + n(13));
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
    rounded_surface(dc, bounds(3, 11, 21, 23), n(5).max(1), color, color);
    rounded_surface(dc, bounds(10, 14, 14, 19), n(3).max(1), cutout, cutout);
    rounded_surface(dc, bounds(11, 17, 13, 21), n(2).max(1), cutout, cutout);
}
