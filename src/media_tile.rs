use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::appearance::Palette;
use crate::clock::{draw_display, draw_text};
use crate::icons::{draw_widget_icon, rounded_surface};
use crate::media::{self, ART_SIZE, Action};

const CONTROL_TOP: i32 = 117;
const CONTROL_SIZE: i32 = 33;
const LEFT: [i32; 3] = [142, 189, 236];

pub fn action_at_cursor(window: HWND) -> Option<Action> {
    let mut cursor = POINT::default();
    unsafe {
        if GetCursorPos(&mut cursor) == 0 || ScreenToClient(window, &mut cursor) == 0 {
            return None;
        }
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let x = cursor.x * 96 / dpi;
    let y = cursor.y * 96 / dpi;
    if !(CONTROL_TOP..CONTROL_TOP + CONTROL_SIZE).contains(&y) {
        return None;
    }
    let index = LEFT
        .iter()
        .position(|left| (*left..*left + CONTROL_SIZE).contains(&x))?;
    media::with_track(|track| track.enabled[index].then_some(Action::ALL[index]))
}

pub fn paint(window: HWND, dc: HDC, palette: &Palette, label: Option<&str>) {
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let s = |value| value * dpi / 96;
    let rect = |x, y, width, height| RECT {
        left: s(x),
        top: s(y),
        right: s(x + width),
        bottom: s(y + height),
    };
    media::with_track(|track| {
        let art = rect(18, 34, 108, 108);
        if let Some(image) = track
            .art
            .as_ref()
            .filter(|image| image.len() == (ART_SIZE * ART_SIZE * 4) as usize)
        {
            paint_art(dc, art, image);
        } else {
            rounded_surface(dc, art, s(13), palette.sidebar, palette.edge);
            draw_widget_icon(
                dc,
                media::INDEX,
                s(55),
                s(71),
                s(34),
                palette.accent[media::INDEX],
            );
        }
        draw_text(
            dc,
            s(142),
            s(29),
            s(11),
            palette.muted,
            label.unwrap_or("NOW PLAYING"),
        );
        let title = if track.title.is_empty() {
            "Nothing playing".to_owned()
        } else {
            track.title.clone()
        };
        let artist = if track.artist.is_empty() && track.title.is_empty() {
            "Start music in a player".to_owned()
        } else {
            track.artist.clone()
        };
        let state = unsafe { SaveDC(dc) };
        if state != 0 {
            unsafe { IntersectClipRect(dc, s(142), s(52), s(342), s(108)) };
            draw_display(dc, s(142), s(54), s(22), palette.text, &title);
            draw_text(dc, s(142), s(84), s(14), palette.muted, &artist);
            unsafe { RestoreDC(dc, state) };
        }

        for (index, left) in LEFT.into_iter().enumerate() {
            let active = track.enabled[index];
            let bounds = rect(left, CONTROL_TOP, CONTROL_SIZE, CONTROL_SIZE);
            let surface = if index == 1 && active {
                palette.accent[media::INDEX]
            } else {
                palette.sidebar
            };
            let glyph = if index == 1 && active {
                palette.background
            } else if active {
                palette.text
            } else {
                palette.muted
            };
            rounded_surface(
                dc,
                bounds,
                s(CONTROL_SIZE),
                surface,
                if active { surface } else { palette.edge },
            );
            draw_transport(
                dc,
                s(left + 9),
                s(CONTROL_TOP + 9),
                s(15),
                index,
                track.playing,
                glyph,
            );
        }
    });
}

fn paint_art(dc: HDC, bounds: RECT, image: &[u8]) {
    unsafe {
        let state = SaveDC(dc);
        let region =
            CreateRoundRectRgn(bounds.left, bounds.top, bounds.right, bounds.bottom, 10, 10);
        if state != 0 && !region.is_null() {
            ExtSelectClipRgn(dc, region, RGN_AND);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ART_SIZE as i32,
                biHeight: -(ART_SIZE as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        StretchDIBits(
            dc,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            0,
            0,
            ART_SIZE as i32,
            ART_SIZE as i32,
            image.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if state != 0 {
            RestoreDC(dc, state);
        }
        if !region.is_null() {
            DeleteObject(region);
        }
    }
}

fn draw_transport(
    dc: HDC,
    x: i32,
    y: i32,
    size: i32,
    index: usize,
    playing: bool,
    color: COLORREF,
) {
    let point = |px, py| POINT {
        x: x + px * size / 16,
        y: y + py * size / 16,
    };
    unsafe {
        let brush = CreateSolidBrush(color);
        if brush.is_null() {
            return;
        }
        let previous_brush = SelectObject(dc, brush);
        let previous_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let bar = |left, right| {
            let a = point(left, 2);
            let b = point(right, 14);
            Rectangle(dc, a.x, a.y, b.x, b.y);
        };
        if index == 1 && playing {
            bar(3, 7);
            bar(9, 13);
        } else {
            let points = match index {
                0 => {
                    bar(1, 3);
                    [point(13, 2), point(3, 8), point(13, 14)]
                }
                2 => {
                    bar(13, 15);
                    [point(3, 2), point(13, 8), point(3, 14)]
                }
                _ => [point(4, 1), point(15, 8), point(4, 15)],
            };
            Polygon(dc, points.as_ptr(), 3);
        }
        SelectObject(dc, previous_pen);
        SelectObject(dc, previous_brush);
        DeleteObject(brush);
    }
}
