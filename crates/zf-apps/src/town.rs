use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Citizen {
    pub id: String,
    pub name: String,
    pub energy: f32,
    pub social: f32,
    pub focus: f32,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TownEvent {
    pub day: u32,
    pub citizen_id: String,
    pub kind: String,
    pub detail: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Town {
    pub citizens: Vec<Citizen>,
    pub day: u32,
    pub events: Vec<TownEvent>,
}

impl Town {
    pub fn tick(&mut self) {
        self.day += 1;
        for citizen in &mut self.citizens {
            citizen.energy = (citizen.energy - 0.18).clamp(0.0, 1.0);
            citizen.social = (citizen.social + 0.08).clamp(0.0, 1.0);
            citizen.focus = (citizen.focus - 0.05).clamp(0.0, 1.0);
            let kind = if citizen.energy < 0.25 {
                citizen.energy = (citizen.energy + 0.35).min(1.0);
                "rest"
            } else if citizen.social > 0.75 {
                citizen.social = 0.4;
                "socialize"
            } else {
                citizen.focus = (citizen.focus + 0.12).min(1.0);
                "work"
            };
            self.events.push(TownEvent {
                day: self.day,
                citizen_id: citizen.id.clone(),
                kind: kind.into(),
                detail: serde_json::json!({
                    "energy": citizen.energy,
                    "social": citizen.social,
                    "focus": citizen.focus,
                    "at": Utc::now()
                }),
            });
        }
    }
}

#[allow(dead_code)]
fn _time(_: DateTime<Utc>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn town_tick_updates_citizens() {
        let mut town = Town {
            citizens: vec![Citizen {
                id: "1".into(),
                name: "Lin".into(),
                energy: 0.5,
                social: 0.5,
                focus: 0.5,
                role: "engineer".into(),
            }],
            ..Town::default()
        };
        town.tick();
        assert_eq!(town.day, 1);
        assert_eq!(town.events.len(), 1);
    }
}
