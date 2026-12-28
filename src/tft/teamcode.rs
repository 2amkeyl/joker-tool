use std::collections::HashMap;

use serde_json::Value;

pub const TEAMPLANNER_URL: &str = "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/tftchampions-teamplanner.json";

pub const MAX_SLOTS: usize = 10;

#[derive(Clone, Debug, Default)]
pub struct PlannerMap {
    code_of: HashMap<String, u32>,
}

impl PlannerMap {
    pub fn from_value(root: &Value, set_key: &str) -> Option<Self> {
        let object = root.as_object()?;
        let champions = object
            .get(set_key)
            .or_else(|| {
                object
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(set_key))
                    .map(|(_, value)| value)
            })?
            .as_array()?;

        let mut code_of = HashMap::new();
        let mut any = false;
        for raw in champions {
            let Some(character_id) = raw.get("character_id").and_then(Value::as_str) else {
                continue;
            };
            any = true;
            let planner_code = number(raw.get("team_planner_code"))
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&code| code != 0);
            if let Some(code) = planner_code {
                code_of.insert(character_id.to_ascii_lowercase(), code);
            }
        }
        any.then_some(Self { code_of })
    }

    fn code_for(&self, api_name: &str) -> Option<u32> {
        self.code_of.get(&api_name.to_ascii_lowercase()).copied()
    }

    pub fn encode<'a>(
        &self,
        set_id: &str,
        champions: impl IntoIterator<Item = &'a str>,
    ) -> Option<String> {
        let mut slots = String::new();
        let mut count = 0;
        for api_name in champions.into_iter().take(MAX_SLOTS) {
            let code = self.code_for(api_name)?;
            if code > 0xfff {
                return None;
            }
            slots.push_str(&format!("{code:03x}"));
            count += 1;
        }
        if count == 0 {
            return None;
        }
        while slots.len() < MAX_SLOTS * 3 {
            slots.push('0');
        }
        Some(format!("02{slots}{set_id}"))
    }
}

fn number(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "TFTSet16": [
                {"character_id": "TFT16_Kindred", "display_name": "Kindred", "tier": 5, "team_planner_code": 0x358},
                {"character_id": "TFT16_Skarner", "display_name": "Skarner", "tier": 4, "team_planner_code": 0x01a},
                {"character_id": "TFT16_Lucian", "display_name": "Lucian & Senna", "tier": 5, "team_planner_code": 0x034},
                {"character_id": "TFT16_Aatrox", "display_name": "Aatrox", "tier": 1, "team_planner_code": 0x001}
            ]
        })
    }

    #[test]
    fn encode_pads_and_ignores_case() {
        let map = PlannerMap::from_value(&sample(), "TFTSet16").unwrap();
        let code = map
            .encode("TFTSet16", ["tft16_kindred", "TFT16_Skarner"])
            .unwrap();
        assert_eq!(code, "0235801a000000000000000000000000TFTSet16");
    }

    #[test]
    fn encode_fails_on_unknown_champion_or_empty() {
        let map = PlannerMap::from_value(&sample(), "TFTSet16").unwrap();
        assert!(map.encode("TFTSet16", ["TFT16_Nobody"]).is_none());
        assert!(map.encode("TFTSet16", []).is_none());
    }

    #[test]
    fn set_key_is_matched_without_case() {
        assert!(PlannerMap::from_value(&sample(), "tftset16").is_some());
    }

    #[test]
    fn missing_set_gives_none() {
        assert!(PlannerMap::from_value(&sample(), "TFTSet99").is_none());
    }
}
