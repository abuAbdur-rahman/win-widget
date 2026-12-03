use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::STATE_SYSTEM_PRESSED;
use windows_sys::Win32::UI::WindowsAndMessaging::SCROLLBARINFO;
use windows_sys::w;

use super::geometry::{BODY, BUTTON_RADIUS, GAP, ICON, INSET, NAV_RADIUS, SMALL, scale};
use super::updates::Tone;
use crate::appearance::{self, Palette};
use crate::icons::{
    Symbol, draw_lock, draw_symbol, draw_widget_icon, rounded_outline, rounded_surface,
};

pub struct Style {
    pub palette: Palette,
    pub accent: COLORREF,
    on_accent: COLORREF,
    selection: COLORREF,
    hover: COLORREF,
    pressed: COLORREF,
    primary_hover: COLORREF,
    primary_pressed: COLORREF,
    outline: COLORREF,
    good: COLORREF,
    warning: COLORREF,
}

const fn rgb(value: u32) -> COLORREF {
    ((value & 0xff) << 16) | (value & 0xff00) | ((value >> 16) & 0xff)
}

impl Style {
    pub fn current() -> Self {
        let current = appearance::current();
        let accent = current.palette().accent;
        if current.light {
            Self {
                palette: Palette {
                    background: rgb(0xF3F5F9),
                    sidebar: rgb(0xE9EEF6),
                    surface: rgb(0xFFFFFF),
                    edge: rgb(0xCDD6E4),
                    text: rgb(0x18263B),
                    muted: rgb(0x4D5D73),
                    accent,
                },
                accent: rgb(0x3155B3),
                on_accent: rgb(0xFFFFFF),
                selection: rgb(0xDCE7FE),
                hover: rgb(0xE7EDF9),
                pressed: rgb(0xCADAFB),
                primary_hover: rgb(0x294A9F),
                primary_pressed: rgb(0x213C85),
                outline: rgb(0x74839B),
                good: rgb(0x256245),
                warning: rgb(0x962F2B),
            }
        } else {
            Self {
                palette: Palette {
                    background: rgb(0x171B22),
                    sidebar: rgb(0x11151C),
                    surface: rgb(0x202732),
                    edge: rgb(0x384355),
                    text: rgb(0xF0F4FB),
                    muted: rgb(0xB0BED1),
                    accent,
                },
                accent: rgb(0xAEC5FF),
                on_accent: rgb(0x162547),
                selection: rgb(0x283752),
                hover: rgb(0x2D3849),
                pressed: rgb(0x37465D),
                primary_hover: rgb(0xC2D3FF),
                primary_pressed: rgb(0x8EABE9),
                outline: rgb(0x75839A),
                good: rgb(0x9BDDBB),
                warning: rgb(0xFFB6A1),
            }
        }
    }

    pub fn status(&self, tone: Tone) -> COLORREF {
        match tone {
            Tone::Neutral => self.palette.text,
            Tone::Good => self.good,
            Tone::Warning => self.warning,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Role {
    Primary,
    Secondary,
    Choice,
    Rail { stacked: bool },
}

#[derive(Clone, Copy)]
pub struct State {
    pub enabled: bool,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub selected: bool,
}

pub struct Button<'a> {
    pub title: &'a str,
    pub symbol: Option<Symbol>,
    pub role: Role,
    pub menu: bool,
    pub lock: Option<bool>,
}

fn colors(style: &Style, role: Role, state: State) -> (COLORREF, COLORREF, Option<COLORREF>) {
    let p = &style.palette;
    let rail = matches!(role, Role::Rail { .. });
    let (base, text, focus) = if !state.enabled {
        (
            if rail { p.sidebar } else { p.surface },
            p.muted,
            style.accent,
        )
    } else if matches!(role, Role::Primary) {
        let fill = if state.pressed {
            style.primary_pressed
        } else if state.hovered {
            style.primary_hover
        } else {
            style.accent
        };
        (fill, style.on_accent, style.on_accent)
    } else {
        let fill = if state.pressed {
            style.pressed
        } else if state.hovered {
            style.hover
        } else if state.selected {
            style.selection
        } else if rail {
            p.sidebar
        } else {
            p.surface
        };
        let text = if state.selected {
            style.accent
        } else if rail {
            p.muted
        } else {
            p.text
        };
        (fill, text, style.accent)
    };
    (
        base,
        text,
        (state.enabled && state.focused).then_some(focus),
    )
}

pub fn button(dc: HDC, bounds: RECT, dpi: i32, style: &Style, state: State, button: Button<'_>) {
    let px = |value| scale(value, dpi);
    let p = &style.palette;
    let rail = matches!(button.role, Role::Rail { .. });
    let (base, ink, focus) = colors(style, button.role, state);
    let edge = if rail || state.selected || (matches!(button.role, Role::Primary) && state.enabled)
    {
        base
    } else {
        p.edge
    };
    fill(dc, &bounds, if rail { p.sidebar } else { p.surface });
    let radius = px(if rail { NAV_RADIUS } else { BUTTON_RADIUS });
    rounded_surface(dc, bounds, radius, base, edge);

    let icon_size = px(ICON);
    let mut text = bounds;
    if matches!(button.role, Role::Rail { stacked: true }) {
        if let Some(symbol) = button.symbol {
            let top = bounds.top + ((bounds.bottom - bounds.top - px(34)) / 2).max(px(2));
            draw_symbol(
                dc,
                RECT {
                    top,
                    bottom: top + px(18),
                    ..bounds
                },
                icon_size,
                symbol,
                ink,
            );
            text.top = top + px(18);
        }
        line(
            dc,
            text,
            px(SMALL),
            FW_NORMAL as i32,
            ink,
            button.title,
            true,
        );
    } else if button.title.is_empty() {
        if let Some(symbol) = button.symbol {
            draw_symbol(dc, bounds, icon_size, symbol, ink);
        }
    } else {
        let inset = if matches!(button.role, Role::Choice) {
            14
        } else {
            INSET
        };
        text.left += px(inset);
        text.right -= px(inset);
        let has_icon = button.symbol.is_some() || button.lock.is_some();
        let icon_box = RECT {
            left: text.left,
            right: text.left + icon_size,
            ..bounds
        };
        if let Some(symbol) = button.symbol {
            draw_symbol(dc, icon_box, icon_size, symbol, ink);
        }
        if let Some(locked) = button.lock {
            draw_lock(
                dc,
                icon_box.left,
                (bounds.top + bounds.bottom - icon_size) / 2,
                icon_size,
                ink,
                base,
                locked,
            );
        }
        if has_icon {
            text.left = icon_box.right + px(GAP);
        }
        if button.menu || matches!(button.role, Role::Choice) {
            let badge = RECT {
                left: text.right - icon_size,
                right: text.right,
                ..bounds
            };
            if button.menu {
                draw_symbol(dc, badge, px(12), Symbol::ChevronDown, ink);
            }
            if matches!(button.role, Role::Choice) && state.selected {
                draw_symbol(dc, badge, px(12), Symbol::Check, ink);
            }
            text.right = badge.left - px(3);
        }
        line(
            dc,
            text,
            px(BODY),
            FW_NORMAL as i32,
            ink,
            button.title,
            !has_icon && !button.menu,
        );
    }
    if let Some(color) = focus
        && !(rail && state.selected)
    {
        ring(dc, bounds, dpi, color, radius);
    }
}

pub fn widget(
    dc: HDC,
    bounds: RECT,
    dpi: i32,
    style: &Style,
    state: State,
    index: usize,
    title: &str,
) {
    let px = |value| scale(value, dpi);
    let p = &style.palette;
    let row = if state.pressed {
        style.pressed
    } else if state.hovered {
        style.hover
    } else {
        p.surface
    };
    fill(dc, &bounds, row);
    let middle = (bounds.top + bounds.bottom) / 2;
    let leading = bounds.left + px(INSET);
    if index != 0 {
        fill(
            dc,
            &RECT {
                left: leading,
                top: bounds.top,
                right: bounds.right - px(INSET),
                bottom: bounds.top + 1,
            },
            p.edge,
        );
    }
    rounded_surface(
        dc,
        RECT {
            left: leading,
            right: leading + px(32),
            top: middle - px(16),
            bottom: middle + px(16),
        },
        px(12),
        p.sidebar,
        p.sidebar,
    );
    draw_widget_icon(dc, index, leading + px(6), middle - px(10), px(20), p.muted);

    let track = RECT {
        left: bounds.right - px(INSET + 40),
        right: bounds.right - px(INSET),
        top: middle - px(11),
        bottom: middle + px(11),
    };
    let text = RECT {
        left: leading + px(44),
        right: track.left - px(INSET),
        ..bounds
    };
    line(
        dc,
        RECT {
            top: middle - px(19),
            bottom: middle,
            ..text
        },
        px(BODY),
        FW_SEMIBOLD as i32,
        p.text,
        title,
        false,
    );
    let detail = [
        "Clock 1",
        "Clock 2",
        "Calendar",
        "Artwork and playback",
        "CPU, memory, and disk",
    ][index];
    line(
        dc,
        RECT {
            top: middle + px(1),
            bottom: middle + px(18),
            ..text
        },
        px(SMALL),
        FW_NORMAL as i32,
        p.muted,
        detail,
        false,
    );

    let (track_fill, track_edge, thumb) = if state.selected {
        (style.accent, style.accent, style.on_accent)
    } else {
        (p.surface, style.outline, p.muted)
    };
    rounded_surface(dc, track, px(22), track_fill, track_edge);
    let thumb_x = if state.selected {
        track.right - px(17)
    } else {
        track.left + px(5)
    };
    rounded_surface(
        dc,
        RECT {
            left: thumb_x,
            right: thumb_x + px(12),
            top: middle - px(6),
            bottom: middle + px(6),
        },
        px(12),
        thumb,
        thumb,
    );
    if state.focused {
        ring(dc, bounds, dpi, style.accent, px(NAV_RADIUS));
    }
}

pub fn slider(dc: HDC, bounds: RECT, dpi: i32, style: &Style, percent: i32, focused: bool) {
    let px = |value| scale(value, dpi);
    let p = &style.palette;
    fill(dc, &bounds, p.surface);

    let height = px(4);
    let thumb = px(18);
    let middle = (bounds.top + bounds.bottom) / 2;
    let start = bounds.left + thumb / 2;
    let end = bounds.right - thumb / 2;
    let value = percent.clamp(0, 100);
    let head = start + (end - start) * value / 100;
    let track = RECT {
        left: start,
        top: middle - height / 2,
        right: end,
        bottom: middle - height / 2 + height,
    };
    rounded_surface(dc, track, height, p.edge, p.edge);
    if head > start {
        rounded_surface(
            dc,
            RECT {
                right: head,
                ..track
            },
            height,
            style.accent,
            style.accent,
        );
    }
    // A surface-colored halo keeps the thumb readable over the filled track.
    let halo = thumb / 2 + px(3);
    rounded_surface(
        dc,
        RECT {
            left: head - halo,
            top: middle - halo,
            right: head + halo,
            bottom: middle + halo,
        },
        halo * 2,
        p.surface,
        p.surface,
    );
    rounded_surface(
        dc,
        RECT {
            left: head - thumb / 2,
            top: middle - thumb / 2,
            right: head + thumb / 2,
            bottom: middle + thumb / 2,
        },
        thumb,
        style.accent,
        style.accent,
    );
    if focused {
        ring(dc, bounds, dpi, style.accent, bounds.bottom - bounds.top);
    }
}

pub fn fill(dc: HDC, bounds: &RECT, color: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, bounds, GetStockObject(DC_BRUSH));
    }
}

pub fn scrollbar(dc: HDC, bounds: RECT, dpi: i32, info: Option<SCROLLBARINFO>) {
    let style = Style::current();
    let p = &style.palette;
    fill(dc, &bounds, p.sidebar);
    let Some(info) = info else { return };
    let height = bounds.bottom - bounds.top;
    let end = info.dxyLineButton.clamp(0, height / 2);
    let icon = scale(10, dpi);
    draw_symbol(
        dc,
        RECT {
            bottom: bounds.top + end,
            ..bounds
        },
        icon,
        Symbol::Up,
        p.muted,
    );
    draw_symbol(
        dc,
        RECT {
            top: bounds.bottom - end,
            ..bounds
        },
        icon,
        Symbol::Down,
        p.muted,
    );
    if info.xyThumbTop < info.xyThumbBottom {
        let inset = scale(4, dpi);
        let thumb = RECT {
            left: bounds.left + inset,
            right: bounds.right - inset,
            top: bounds.top + info.xyThumbTop.clamp(end, height - end),
            bottom: bounds.top + info.xyThumbBottom.clamp(end, height - end),
        };
        let color = if info.rgstate[3] & STATE_SYSTEM_PRESSED != 0 {
            style.accent
        } else {
            style.outline
        };
        rounded_surface(dc, thumb, scale(6, dpi), color, color);
    }
}

fn ring(dc: HDC, bounds: RECT, dpi: i32, color: COLORREF, diameter: i32) {
    let inset = scale(2, dpi);
    let inner = RECT {
        left: bounds.left + inset,
        top: bounds.top + inset,
        right: bounds.right - inset,
        bottom: bounds.bottom - inset,
    };
    rounded_outline(
        dc,
        inner,
        (diameter - 2 * inset).max(1),
        color,
        scale(2, dpi),
    );
}

pub fn font(size: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            w!("Segoe UI Variable Text"),
        )
    }
}

fn draw(
    dc: HDC,
    mut bounds: RECT,
    size: i32,
    weight: i32,
    color: COLORREF,
    text: &str,
    flags: u32,
) {
    if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let font = font(size, weight);
    if font.is_null() {
        return;
    }
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            wide.as_ptr(),
            wide.len() as i32,
            &mut bounds,
            flags | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    }
}

fn line(dc: HDC, bounds: RECT, size: i32, weight: i32, color: COLORREF, text: &str, center: bool) {
    draw(
        dc,
        bounds,
        size,
        weight,
        color,
        text,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | if center { DT_CENTER } else { DT_LEFT },
    );
}

pub fn wrapped(dc: HDC, bounds: RECT, size: i32, color: COLORREF, text: &str) {
    draw(
        dc,
        bounds,
        size,
        FW_NORMAL as i32,
        color,
        text,
        DT_WORDBREAK,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_button_has_distinct_focus_and_pointer_states() {
        let style = Style::current();
        let rest = State {
            enabled: true,
            focused: false,
            hovered: false,
            pressed: false,
            selected: false,
        };
        let (background, _, _) = colors(&style, Role::Primary, rest);
        let focused = colors(
            &style,
            Role::Primary,
            State {
                focused: true,
                ..rest
            },
        );
        assert_eq!(focused.0, background);
        assert!(focused.2.is_some_and(|ring| ring != background));
        let hover = colors(
            &style,
            Role::Primary,
            State {
                hovered: true,
                ..rest
            },
        )
        .0;
        let pressed = colors(
            &style,
            Role::Primary,
            State {
                pressed: true,
                ..rest
            },
        )
        .0;
        assert_ne!(background, hover);
        assert_ne!(hover, pressed);
    }
}
