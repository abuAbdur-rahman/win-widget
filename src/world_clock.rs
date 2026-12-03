use std::cell::Cell;
use std::ptr::null;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CITY_COUNT: usize = 12;
const CITIES: [(&str, Tz); CITY_COUNT] = [
    ("Lagos", chrono_tz::Africa::Lagos),
    ("Toronto", chrono_tz::America::Toronto),
    ("London", chrono_tz::Europe::London),
    ("New York", chrono_tz::America::New_York),
    ("Los Angeles", chrono_tz::America::Los_Angeles),
    ("Paris", chrono_tz::Europe::Paris),
    ("Johannesburg", chrono_tz::Africa::Johannesburg),
    ("Dubai", chrono_tz::Asia::Dubai),
    ("Mumbai", chrono_tz::Asia::Kolkata),
    ("Singapore", chrono_tz::Asia::Singapore),
    ("Tokyo", chrono_tz::Asia::Tokyo),
    ("Sydney", chrono_tz::Australia::Sydney),
];

thread_local! {
    static ZONES: Cell<[usize; 2]> = const { Cell::new([0, 1]) };
}

pub fn load() {
    if let Ok(data) = crate::clock::settings_path("time-zones").and_then(std::fs::read_to_string) {
        let mut values = data.lines();
        let mut selected = [0, 1];
        for slot in &mut selected {
            if let Some(name) = values.next()
                && let Some(index) = CITIES.iter().position(|(_, zone)| zone.name() == name)
            {
                *slot = index;
            }
        }
        ZONES.set(selected);
    }
}

pub fn city(index: usize) -> &'static str {
    CITIES[ZONES.get()[index]].0
}

pub fn display(index: usize, now: DateTime<Utc>) -> (String, String) {
    display_zone(ZONES.get()[index], now)
}

pub fn zone_city(index: usize) -> &'static str {
    CITIES[index].0
}

pub fn zone_name(index: usize) -> &'static str {
    CITIES[index].1.name()
}

pub fn zone_index(value: &str) -> Option<usize> {
    CITIES.iter().position(|(_, zone)| zone.name() == value)
}

pub fn display_zone(index: usize, now: DateTime<Utc>) -> (String, String) {
    let (name, zone) = CITIES[index];
    let local = now.with_timezone(&zone);
    (
        format!("{name}  ·  {}", local.format("%Z")),
        local.format("%H:%M").to_string(),
    )
}

pub fn choose(parent: HWND, button: HWND, index: usize) -> std::io::Result<bool> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let mut zones = ZONES.get();
        for (region, members) in [
            ("Africa", &[0, 6][..]),
            ("Americas", &[1, 3, 4][..]),
            ("Europe", &[2, 5][..]),
            ("Asia and Oceania", &[7, 8, 9, 10, 11][..]),
        ] {
            let submenu = CreatePopupMenu();
            if submenu.is_null() {
                let error = std::io::Error::last_os_error();
                DestroyMenu(menu);
                return Err(error);
            }
            for &id in members {
                let label: Vec<u16> = CITIES[id].0.encode_utf16().chain([0]).collect();
                let checked = if zones[index] == id {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                AppendMenuW(submenu, MF_STRING | checked, id + 1, label.as_ptr());
            }
            let label: Vec<u16> = region.encode_utf16().chain([0]).collect();
            let checked = if members.contains(&zones[index]) {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            if AppendMenuW(menu, MF_POPUP | checked, submenu as usize, label.as_ptr()) == 0 {
                let error = std::io::Error::last_os_error();
                DestroyMenu(submenu);
                DestroyMenu(menu);
                return Err(error);
            }
        }
        let mut bounds = RECT::default();
        GetClientRect(button, &mut bounds);
        let mut point = POINT {
            x: 0,
            y: bounds.bottom,
        };
        ClientToScreen(button, &mut point);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            parent,
            null(),
        );
        DestroyMenu(menu);
        if command == 0 || zones[index] == command as usize - 1 {
            return Ok(false);
        }
        zones[index] = command as usize - 1;
        let data = zones.map(|value| CITIES[value].1.name()).join("\n");
        crate::clock::write_setting("time-zones", data.as_bytes())?;
        ZONES.set(zones);
        Ok(true)
    }
}
