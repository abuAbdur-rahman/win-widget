use serde::{Deserialize, Serialize};

pub const CAPACITY: usize = 16;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Clock,
    Date,
    NowPlaying,
    System,
}

impl Kind {
    pub fn uses_zone(self) -> bool {
        matches!(self, Self::Clock | Self::Date)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    pub id: u64,
    #[serde(flatten)]
    pub settings: Settings,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(rename = "type")]
    pub kind: Kind,
    pub time_zone: Option<String>,
    pub title: Option<String>,
    #[serde(default = "visible")]
    pub visible: bool,
    pub position: Option<[i32; 2]>,
}

fn visible() -> bool {
    true
}

impl Settings {
    pub fn new(kind: Kind, zone: Option<&str>) -> Self {
        Self {
            kind,
            time_zone: zone.map(str::to_owned),
            title: None,
            visible: true,
            position: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.kind.uses_zone() {
            if self
                .time_zone
                .as_deref()
                .is_none_or(|zone| zone.parse::<chrono_tz::Tz>().is_err())
            {
                return Err("Clocks and dates require a valid IANA time zone.".into());
            }
        } else if self.time_zone.is_some() {
            return Err("Only clocks and dates have a time zone.".into());
        }
        if self.title.as_ref().is_some_and(|title| {
            title.trim().is_empty()
                || title.chars().count() > 48
                || title.chars().any(char::is_control)
        }) {
            return Err(
                "Titles must be between 1 and 48 characters without control characters.".into(),
            );
        }
        if self
            .position
            .is_some_and(|p| p.iter().any(|v| !(-100_000..=100_000).contains(v)))
        {
            return Err("Position must be within ±100000 desktop pixels.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Store {
    pub next_id: u64,
    pub slots: [Option<Widget>; CAPACITY],
}

impl Default for Store {
    fn default() -> Self {
        Self {
            next_id: 1,
            slots: std::array::from_fn(|_| None),
        }
    }
}

impl Store {
    pub fn add(&mut self, settings: Settings) -> Result<Widget, String> {
        settings.validate()?;
        let slot = self
            .slots
            .iter_mut()
            .find(|item| item.is_none())
            .ok_or("The desktop already has 16 widgets. Delete one to make room.")?;
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("Widget IDs are exhausted.")?;
        let widget = Widget { id, settings };
        *slot = Some(widget.clone());
        Ok(widget)
    }

    pub fn index(&self, id: u64) -> Result<usize, String> {
        self.slots
            .iter()
            .position(|widget| widget.as_ref().is_some_and(|widget| widget.id == id))
            .ok_or_else(|| format!("Widget {id} was not found."))
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        if self.next_id == 0 {
            return Err("Invalid next widget ID.".into());
        }
        for widget in self.slots.iter().flatten() {
            if widget.id == 0 || widget.id >= self.next_id || !ids.insert(widget.id) {
                return Err("Invalid or duplicate widget ID.".into());
            }
            widget.settings.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_round_trips_with_stable_ids() {
        let mut store = Store::default();
        for (kind, zone) in [
            (Kind::Clock, Some("Europe/London")),
            (Kind::Date, Some("Asia/Kolkata")),
            (Kind::NowPlaying, None),
            (Kind::System, None),
        ] {
            let widget = store.add(Settings::new(kind, zone)).unwrap();
            assert_eq!(store.index(widget.id).unwrap() as u64 + 1, widget.id);
        }
        let json = serde_json::to_value(&store).unwrap();
        assert_eq!(json["slots"][0]["timeZone"], "Europe/London");
        assert_eq!(json["slots"][2]["type"], "now-playing");
        let mut restored: Store = serde_json::from_value(json).unwrap();
        assert!(restored.validate().is_ok());
        restored.slots[0] = None;
        let replacement = restored.add(Settings::new(Kind::System, None)).unwrap();
        assert_eq!(replacement.id, 5);
        assert!(restored.index(1).is_err());
        assert_eq!(restored.index(5).unwrap(), 0);
    }

    #[test]
    fn invalid_settings_do_not_consume_a_slot_or_id() {
        let mut store = Store::default();
        assert!(
            store
                .add(Settings::new(Kind::Clock, Some("Atlantis")))
                .is_err()
        );
        assert!(
            store
                .add(Settings::new(Kind::System, Some("Europe/London")))
                .is_err()
        );
        assert_eq!(store.next_id, 1);
        assert!(store.slots.iter().all(Option::is_none));
    }
}
