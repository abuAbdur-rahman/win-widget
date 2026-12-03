use chrono_tz::Tz;
use std::cell::Cell;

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

pub fn selected_zone(index: usize) -> &'static str {
    zone_name(ZONES.get()[index])
}

pub fn zone_city(index: usize) -> &'static str {
    CITIES[index].0
}

pub fn zone_name(index: usize) -> &'static str {
    CITIES[index].1.name()
}
