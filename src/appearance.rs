use std::cell::Cell;

use windows_sys::Win32::Foundation::COLORREF;

#[derive(Clone, Copy)]
pub struct Appearance {
    pub light: bool,
    pub opacity: u8,
}

pub const MIN_OPACITY_PERCENT: i32 = 0;
pub const MAX_OPACITY_PERCENT: i32 = 100;
pub const DEFAULT_OPACITY: u8 = 224;

pub fn opacity_percent(opacity: u8) -> i32 {
    (i32::from(opacity) * 100 + 127) / 255
}

pub fn opacity_alpha(percent: i32) -> u8 {
    (percent.clamp(MIN_OPACITY_PERCENT, MAX_OPACITY_PERCENT) * 255 / 100) as u8
}

thread_local! {
    static CURRENT: Cell<Appearance> = const {
        Cell::new(Appearance { light: false, opacity: DEFAULT_OPACITY })
    };
}

pub fn current() -> Appearance {
    CURRENT.get()
}

pub fn set(value: Appearance) {
    CURRENT.set(value);
}

pub struct Palette {
    pub background: COLORREF,
    pub sidebar: COLORREF,
    pub surface: COLORREF,
    pub edge: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
    pub accent: [COLORREF; 5],
}

impl Appearance {
    pub fn palette(self) -> Palette {
        if self.light {
            Palette {
                background: 0x00fa_f7f2,
                sidebar: 0x00f1_eae3,
                surface: 0x00ff_ffff,
                edge: 0x00df_d6cc,
                text: 0x002f_2016,
                muted: 0x0066_5243,
                accent: [
                    0x002e_458f,
                    0x00a1_590b,
                    0x009c_3978,
                    0x0040_287c,
                    0x0051_5c12,
                ],
            }
        } else {
            Palette {
                background: 0x0020_1512,
                sidebar: 0x002c_1e1a,
                surface: 0x003d_2924,
                edge: 0x0058_4237,
                text: 0x00f9_f4ef,
                muted: 0x00d5_c2b4,
                accent: [
                    0x0088_b8ff,
                    0x00ff_c97f,
                    0x00fa_bcda,
                    0x00bb_b7ff,
                    0x00c5_f4a2,
                ],
            }
        }
    }
}
