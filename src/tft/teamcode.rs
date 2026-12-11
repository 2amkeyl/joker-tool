use std::collections::HashMap;

use serde_json::Value;

pub const TEAMPLANNER_URL: &str = "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/tftchampions-teamplanner.json";

pub const MAX_SLOTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannerChampion {
    pub character_id: String,
    pub name: String,
    pub cost: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeVersion {
    V1,
    V2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCode {
    pub version: CodeVersion,
    pub set_id: String,

    pub slots: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TeamCodeError {
    Empty,
    Format,
    UnsupportedSet(String),

    NoData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedTeam {
    pub set_id: String,
    pub champions: Vec<PlannerChampion>,

    pub unknown: usize,
}

#[derive(Clone, Debug, Default)]
pub struct PlannerMap {
    by_code: HashMap<u32, PlannerChampion>,
    by_index: Vec<PlannerChampion>,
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

        let mut all = Vec::new();
        let mut code_of = HashMap::new();
        let mut by_code = HashMap::new();
        for raw in champions {
            let Some(character_id) = raw.get("character_id").and_then(Value::as_str) else {
                continue;
            };
            let champion = PlannerChampion {
                character_id: character_id.to_owned(),
                name: raw
                    .get("display_name")
                    .and_then(Value::as_str)
                    .unwrap_or(character_id)
                    .to_owned(),
                cost: number(raw.get("tier"))
                    .and_then(|n| u8::try_from(n).ok())
                    .unwrap_or(0),
            };
            let planner_code = number(raw.get("team_planner_code"))
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&code| code != 0);
            if let Some(code) = planner_code {
                code_of.insert(character_id.to_ascii_lowercase(), code);
                by_code.insert(code, champion.clone());
            }
            all.push(champion);
        }
        if all.is_empty() {
            return None;
        }

        all.sort_by(|a, b| {
            a.character_id
                .to_ascii_lowercase()
                .cmp(&b.character_id.to_ascii_lowercase())
                .then_with(|| a.character_id.cmp(&b.character_id))
        });
        Some(Self {
            by_code,
            by_index: all,
            code_of,
        })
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

    pub fn resolve(&self, parsed: &ParsedCode) -> DecodedTeam {
        let mut champions = Vec::new();
        let mut unknown = 0;
        for &slot in parsed.slots.iter().filter(|&&slot| slot != 0) {
            let found = match parsed.version {
                CodeVersion::V2 => self.by_code.get(&slot),
                CodeVersion::V1 => self.by_index.get((slot as usize).wrapping_sub(1)),
            };
            match found {
                Some(champion) => champions.push(champion.clone()),
                None => unknown += 1,
            }
        }
        DecodedTeam {
            set_id: parsed.set_id.clone(),
            champions,
            unknown,
        }
    }
}

fn number(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

pub fn parse_code(code: &str) -> Result<ParsedCode, TeamCodeError> {
    let code = code.trim();
    if code.is_empty() {
        return Err(TeamCodeError::Empty);
    }
    if !code.is_ascii() || code.len() < 2 {
        return Err(TeamCodeError::Format);
    }
    let lower = code.to_ascii_lowercase();
    let set_start = lower.rfind("tftset").ok_or(TeamCodeError::Format)?;
    if set_start < 2 {
        return Err(TeamCodeError::Format);
    }
    let set_id = &code[set_start..];
    if !valid_set_id(&set_id.to_ascii_lowercase()) {
        return Err(TeamCodeError::Format);
    }
    let prefix = &code[..2];
    let hex = &code[2..set_start];
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(TeamCodeError::Format);
    }
    let (version, chunk) = if prefix == "02" {
        (CodeVersion::V2, 3)
    } else {
        (CodeVersion::V1, 2)
    };
    if !hex.len().is_multiple_of(chunk) {
        return Err(TeamCodeError::Format);
    }
    let slots = hex
        .as_bytes()
        .chunks(chunk)
        .map(|part| u32::from_str_radix(std::str::from_utf8(part).unwrap_or("0"), 16).unwrap_or(0))
        .collect();
    Ok(ParsedCode {
        version,
        set_id: set_id.to_owned(),
        slots,
    })
}

fn valid_set_id(lower: &str) -> bool {
    let Some(rest) = lower.strip_prefix("tftset") else {
        return false;
    };
    let (digits, tail) = match rest.split_once("_act") {
        Some((digits, act)) => (digits, Some(act)),
        None => (rest, None),
    };
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    all_digits(digits) && tail.is_none_or(all_digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decode(map: &PlannerMap, code: &str) -> Result<DecodedTeam, TeamCodeError> {
        Ok(map.resolve(&parse_code(code)?))
    }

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
    fn parses_v2_code() {
        let parsed = parse_code("0235801a03435d35b332025336331000TFTSet16").unwrap();
        assert_eq!(parsed.version, CodeVersion::V2);
        assert_eq!(parsed.set_id, "TFTSet16");
        assert_eq!(parsed.slots[0], 0x358);
        assert_eq!(parsed.slots[1], 0x01a);
        assert_eq!(parsed.slots.len(), 10);
    }

    #[test]
    fn parses_act_suffix_and_rejects_garbage() {
        assert!(parse_code("02358TFTSet14_Act2").is_ok());
        assert_eq!(parse_code("  "), Err(TeamCodeError::Empty));
        assert_eq!(parse_code("hello"), Err(TeamCodeError::Format));
        assert_eq!(parse_code("02zzzTFTSet16"), Err(TeamCodeError::Format));
        assert_eq!(parse_code("0235TFTSet16"), Err(TeamCodeError::Format));
        assert_eq!(parse_code("02358TFTSetX"), Err(TeamCodeError::Format));
        assert_eq!(parse_code("Đội hình TFTSet16"), Err(TeamCodeError::Format));
    }

    #[test]
    fn decodes_v2_and_skips_empty_and_unknown() {
        let map = PlannerMap::from_value(&sample(), "TFTSet16").unwrap();
        let team = decode(&map, "0235801a999000000000000000000000TFTSet16").unwrap();
        let names: Vec<_> = team.champions.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Kindred", "Skarner"]);
        assert_eq!(team.unknown, 1);
    }

    #[test]
    fn decodes_v1_by_sorted_index() {
        let map = PlannerMap::from_value(&sample(), "tftset16").unwrap();

        let team = decode(&map, "010402TFTSet16").unwrap();
        let ids: Vec<_> = team
            .champions
            .iter()
            .map(|c| c.character_id.as_str())
            .collect();
        assert_eq!(ids, ["TFT16_Skarner", "TFT16_Kindred"]);
    }

    #[test]
    fn encode_round_trips_and_pads() {
        let map = PlannerMap::from_value(&sample(), "TFTSet16").unwrap();
        let code = map
            .encode("TFTSet16", ["tft16_kindred", "TFT16_Skarner"])
            .unwrap();
        assert_eq!(code, "0235801a000000000000000000000000TFTSet16");
        let team = decode(&map, &code).unwrap();
        assert_eq!(team.champions.len(), 2);
        assert_eq!(team.unknown, 0);
    }

    #[test]
    fn encode_fails_on_unknown_champion_or_empty() {
        let map = PlannerMap::from_value(&sample(), "TFTSet16").unwrap();
        assert!(map.encode("TFTSet16", ["TFT16_Nobody"]).is_none());
        assert!(map.encode("TFTSet16", []).is_none());
    }

    #[test]
    fn missing_set_gives_none() {
        assert!(PlannerMap::from_value(&sample(), "TFTSet99").is_none());
    }
}
