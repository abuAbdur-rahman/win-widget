use std::cell::Cell;
use std::ptr::null;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use windows_sys::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::appearance::Palette;
use crate::clock::{self, WIDGET_COUNT};
use crate::icons::{draw_widget_icon, rounded_surface};

#[derive(Clone, Copy)]
struct Drag {
    index: usize,
    origin: POINT,
    point: POINT,
    bounds: RECT,
}

#[derive(Clone, Copy)]
struct Move {
    index: usize,
    before: POINT,
    after: POINT,
}

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static SELECTED: Cell<Option<usize>> = const { Cell::new(None) };
    static LAST_MOVE: Cell<Option<Move>> = const { Cell::new(None) };
}

struct Projection {
    canvas: RECT,
    desktop: POINT,
    factor: f64,
}

impl Projection {
    fn new(canvas: RECT, dpi: i32) -> Self {
        unsafe {
            let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
            let inset = scale(16, dpi);
            let scale = (f64::from(canvas.right - canvas.left - inset) / f64::from(width))
                .min(f64::from(canvas.bottom - canvas.top - inset) / f64::from(height))
                .max(0.001);
            let w = (f64::from(width) * scale).round() as i32;
            let h = (f64::from(height) * scale).round() as i32;
            let x = (canvas.left + canvas.right - w) / 2;
            let y = (canvas.top + canvas.bottom - h) / 2;
            Self {
                canvas: RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                desktop: POINT {
                    x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                    y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                },
                factor: scale,
            }
        }
    }

    fn project(&self, rect: RECT) -> RECT {
        let x =
            |pos| self.canvas.left + (f64::from(pos - self.desktop.x) * self.factor).round() as i32;
        let y =
            |pos| self.canvas.top + (f64::from(pos - self.desktop.y) * self.factor).round() as i32;
        RECT {
            left: x(rect.left),
            top: y(rect.top),
            right: x(rect.right),
            bottom: y(rect.bottom),
        }
    }

    fn unproject(&self, x: i32, y: i32) -> POINT {
        POINT {
            x: self.desktop.x + (f64::from(x - self.canvas.left) / self.factor).round() as i32,
            y: self.desktop.y + (f64::from(y - self.canvas.top) / self.factor).round() as i32,
        }
    }
}

fn scale(value: i32, dpi: i32) -> i32 {
    value * dpi / 96
}

fn contains(rect: RECT, point: POINT) -> bool {
    (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
}

pub fn selected() -> Option<usize> {
    let current = selection(clock::visibility(), SELECTED.get());
    SELECTED.set(current);
    current
}

fn selection(mask: u8, current: Option<usize>) -> Option<usize> {
    current
        .filter(|index| *index < WIDGET_COUNT && mask & (1 << index) != 0)
        .or_else(|| (0..WIDGET_COUNT).find(|index| mask & (1 << index) != 0))
}

pub fn select(index: usize) {
    SELECTED.set(selection(clock::visibility(), Some(index)));
}

pub fn begin(window: HWND, canvas: RECT, dpi: i32, point: POINT) -> bool {
    let projection = Projection::new(canvas, dpi);
    if !contains(projection.canvas, point) {
        return false;
    }

    for index in 0..WIDGET_COUNT {
        if clock::visibility() & (1 << index) == 0 {
            continue;
        }
        let Some(bounds) = clock::widget_bounds(index).map(|bounds| projection.project(bounds))
        else {
            continue;
        };
        if contains(bounds, point) {
            select(index);
            if !clock::layout_locked() {
                unsafe { SetCapture(window) };
                if unsafe { GetCapture() } == window {
                    DRAG.set(Some(Drag {
                        index,
                        origin: point,
                        point,
                        bounds,
                    }));
                }
            }
            refresh(window);
            return true;
        }
    }
    false
}

pub fn moving() -> bool {
    DRAG.get().is_some()
}

pub fn motion(window: HWND, point: POINT) {
    if let Some(drag) = DRAG.get() {
        DRAG.set(Some(Drag { point, ..drag }));
        refresh(window);
    }
}

pub fn cancel(window: HWND) {
    if DRAG.take().is_some() {
        if unsafe { GetCapture() } == window {
            unsafe { ReleaseCapture() };
        }
        refresh(window);
    }
}

/// Drops the undo record for a widget that no longer exists, so a replacement
/// in the same slot cannot inherit its last move.
pub fn forget(index: usize) {
    if LAST_MOVE.get().is_some_and(|last| last.index == index) {
        LAST_MOVE.set(None);
    }
}

pub fn finish(window: HWND, canvas: RECT, dpi: i32, point: POINT) -> Option<usize> {
    let drag = DRAG.take()?;
    let projection = Projection::new(canvas, dpi);
    let bounds = moved(drag, point, projection.canvas);
    let changed = (bounds.left != drag.bounds.left || bounds.top != drag.bounds.top)
        && move_to(drag.index, projection.unproject(bounds.left, bounds.top));
    unsafe { ReleaseCapture() };
    refresh(window);
    changed.then_some(drag.index)
}

fn origin(index: usize) -> Option<POINT> {
    clock::widget_bounds(index).map(|r| POINT {
        x: r.left,
        y: r.top,
    })
}

fn same(a: POINT, b: POINT) -> bool {
    a.x == b.x && a.y == b.y
}

fn move_to(index: usize, target: POINT) -> bool {
    let Some(before) = origin(index) else {
        return false;
    };
    if same(before, target) || !clock::set_widget_position(index, target) {
        return false;
    }
    let Some(after) = origin(index) else {
        return false;
    };
    if same(before, after) {
        return false;
    }
    LAST_MOVE.set(Some(Move {
        index,
        before,
        after,
    }));
    true
}

pub fn nudge(dx: i32, dy: i32) -> Option<usize> {
    let index = selected()?;
    let bounds = clock::widget_bounds(index)?;
    move_to(index, clock::nudge_target(bounds, dx, dy)).then_some(index)
}

pub fn can_undo() -> bool {
    !clock::layout_locked()
        && LAST_MOVE
            .get()
            .is_some_and(|last| origin(last.index).is_some_and(|current| same(current, last.after)))
}

pub fn undo() -> Option<usize> {
    if !can_undo() {
        return None;
    }
    let last = LAST_MOVE.get()?;
    if !clock::set_widget_position(last.index, last.before) {
        return None;
    }
    LAST_MOVE.set(None);
    select(last.index);
    Some(last.index)
}

fn moved(drag: Drag, point: POINT, canvas: RECT) -> RECT {
    let width = drag.bounds.right - drag.bounds.left;
    let height = drag.bounds.bottom - drag.bounds.top;
    let x = (drag.bounds.left + point.x - drag.origin.x)
        .clamp(canvas.left, (canvas.right - width).max(canvas.left));
    let y = (drag.bounds.top + point.y - drag.origin.y)
        .clamp(canvas.top, (canvas.bottom - height).max(canvas.top));
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

pub fn refresh(window: HWND) {
    unsafe { InvalidateRect(window, null(), 0) };
}

pub fn paint(dc: HDC, canvas: RECT, dpi: i32, palette: &Palette, selection_color: COLORREF) {
    let px = |value| scale(value, dpi);
    let projection = Projection::new(canvas, dpi);
    rounded_surface(dc, canvas, px(16), palette.sidebar, palette.edge);
    rounded_surface(
        dc,
        projection.canvas,
        px(8),
        palette.background,
        palette.edge,
    );
    let state = unsafe { SaveDC(dc) };
    if state == 0 {
        return;
    }
    unsafe {
        let inner = projection.canvas;
        IntersectClipRect(dc, inner.left, inner.top, inner.right, inner.bottom);
    }
    let active = DRAG.get();
    let selected = selected();
    let now = DateTime::<Utc>::from(SystemTime::now());
    // The host stacks the lower indices on top. Draw them last in the preview.
    for index in (0..WIDGET_COUNT).rev() {
        if clock::visibility() & (1 << index) == 0 {
            continue;
        }
        let Some(bounds) = clock::widget_bounds(index) else {
            continue;
        };
        let bounds = if let Some(drag) = active
            && drag.index == index
        {
            moved(drag, drag.point, projection.canvas)
        } else {
            projection.project(bounds)
        };
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            continue;
        }
        let clip = unsafe { SaveDC(dc) };
        if clip == 0 {
            continue;
        }
        unsafe { IntersectClipRect(dc, bounds.left, bounds.top, bounds.right, bounds.bottom) };
        let is_selected = selected == Some(index);
        let edge = if is_selected {
            selection_color
        } else {
            palette.edge
        };
        rounded_surface(dc, bounds, px(8), palette.surface, edge);
        if is_selected && bounds.right - bounds.left >= px(14) {
            unsafe {
                SetDCBrushColor(dc, selection_color);
                FillRect(
                    dc,
                    &RECT {
                        left: bounds.left + px(4),
                        top: bounds.top + px(4),
                        right: bounds.left + px(6),
                        bottom: bounds.bottom - px(4),
                    },
                    GetStockObject(DC_BRUSH),
                );
            }
        }
        let icon = (bounds.bottom - bounds.top - px(8))
            .min(bounds.right - bounds.left - px(10))
            .clamp(1, px(16));
        draw_widget_icon(
            dc,
            clock::widget_icon(index),
            bounds.left + px(8),
            bounds.top + px(4),
            icon,
            palette.accent[clock::widget_icon(index)],
        );
        if bounds.right - bounds.left >= px(38) && bounds.bottom - bounds.top >= px(35) {
            let label = match index {
                0 | 1 => clock::clock_display(index, now).1,
                i if i >= clock::BUILTIN_COUNT && !clock::is_system(i) => {
                    clock::clock_display(i, now).1
                }
                2 => "Date".into(),
                _ => clock::widget_name(index),
            };
            draw_preview_label(
                dc,
                RECT {
                    left: bounds.left + px(8),
                    top: bounds.top + icon + px(6),
                    right: bounds.right - px(4),
                    ..bounds
                },
                palette.text,
                &label,
                px(12),
            );
        }
        unsafe { RestoreDC(dc, clip) };
    }
    unsafe { RestoreDC(dc, state) };
}

fn draw_preview_label(dc: HDC, mut bounds: RECT, color: COLORREF, label: &str, size: i32) {
    let text: Vec<u16> = label.encode_utf16().collect();
    unsafe {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            DEFAULT_PITCH as u32,
            w!("Segoe UI Variable Text"),
        );
        if font.is_null() {
            return;
        }
        let previous = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            &mut bounds,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dc, previous);
        DeleteObject(font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_falls_back_to_a_visible_widget_and_empty_has_no_selection() {
        assert_eq!(selection(0, Some(1)), None);
        assert_eq!(selection(0b10100, Some(1)), Some(2));
        assert_eq!(selection(0b10100, Some(4)), Some(4));
    }

    #[test]
    fn preview_drag_is_bounded_using_the_event_position() {
        let origin = POINT { x: 30, y: 40 };
        let drag = Drag {
            index: 2,
            origin,
            point: origin,
            bounds: RECT {
                left: 20,
                top: 25,
                right: 60,
                bottom: 50,
            },
        };
        let bounds = moved(
            drag,
            POINT { x: 900, y: -100 },
            RECT {
                left: 0,
                top: 0,
                right: 180,
                bottom: 100,
            },
        );
        assert_eq!(
            (bounds.left, bounds.top, bounds.right, bounds.bottom),
            (140, 0, 180, 25)
        );
    }
}
