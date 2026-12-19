use std::collections::HashMap;
use std::ops::Deref;

use serde_json::Value;

use super::teamcode::PlannerMap;
use super::{Guide, Snapshot, TraitCount, Unit, guide_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Champion,
    Item,
}

#[derive(Clone, Debug)]
enum PathSegment {
    Key(String),
    Index(usize),
}

#[derive(Clone, Default)]
struct AssetIndex {
    paths: HashMap<String, Vec<PathSegment>>,
}

impl AssetIndex {
    fn build(root: &Value) -> Self {
        let mut explicit = HashMap::new();
        let mut keyed = HashMap::new();
        let mut path = Vec::new();
        collect_asset_paths(root, &mut path, false, &mut explicit, &mut keyed);

        keyed.extend(explicit);
        Self { paths: keyed }
    }

    fn get<'a>(&self, root: &'a Value, api_name: &str) -> Option<&'a Value> {
        let path = self.paths.get(api_name)?;
        let mut current = root;
        for segment in path {
            current = match segment {
                PathSegment::Key(key) => current.get(key.as_str())?,
                PathSegment::Index(index) => current.get(*index)?,
            };
        }
        Some(current)
    }
}

fn is_asset_record(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        [
            "name",
            "displayName",
            "localizedName",
            "title",
            "description",
            "desc",
            "icon",
            "image",
            "cost",
            "traitContributions",
            "breakpoints",
        ]
        .into_iter()
        .any(|key| object.contains_key(key))
    })
}

fn collect_asset_paths(
    value: &Value,
    path: &mut Vec<PathSegment>,
    inside_trait_contributions: bool,
    explicit: &mut HashMap<String, Vec<PathSegment>>,
    keyed: &mut HashMap<String, Vec<PathSegment>>,
) {
    match value {
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                path.push(PathSegment::Index(index));
                collect_asset_paths(child, path, inside_trait_contributions, explicit, keyed);
                path.pop();
            }
        }
        Value::Object(object) => {
            if !inside_trait_contributions
                && let Some(api_name) = object.get("apiName").and_then(Value::as_str)
            {
                explicit
                    .entry(api_name.to_owned())
                    .or_insert_with(|| path.clone());
            }

            for (key, child) in object {
                path.push(PathSegment::Key(key.clone()));
                if !inside_trait_contributions && is_asset_record(child) {
                    keyed.entry(key.clone()).or_insert_with(|| path.clone());
                }
                let nested_in_trait_contributions =
                    inside_trait_contributions || key == "traitContributions";
                collect_asset_paths(child, path, nested_in_trait_contributions, explicit, keyed);
                path.pop();
            }
        }
        _ => {}
    }
}

pub struct TftLibrary {
    data: Snapshot,
    pub set: u32,
    champion_index: AssetIndex,
    item_index: AssetIndex,
    trait_index: AssetIndex,
    guide_trait_summaries: HashMap<String, Vec<TraitCount>>,
    planner: Option<PlannerMap>,
}

impl TftLibrary {
    pub fn build(data: Snapshot, set: u32) -> Self {
        let champion_index = AssetIndex::build(&data.champions);
        let item_index = AssetIndex::build(&data.items);
        let trait_index = AssetIndex::build(&data.traits);

        let mut library = Self {
            set,
            data,
            champion_index,
            item_index,
            trait_index,
            guide_trait_summaries: HashMap::new(),
            planner: None,
        };
        library.build_trait_summaries();
        library
    }

    pub fn set_planner(&mut self, planner: Option<PlannerMap>) {
        self.planner = planner;
    }

    pub fn asset(&self, kind: AssetKind, api_name: &str) -> Option<&Value> {
        match kind {
            AssetKind::Champion => self.champion_index.get(&self.data.champions, api_name),
            AssetKind::Item => self.item_index.get(&self.data.items, api_name),
        }
    }

    pub fn champion(&self, api_name: &str) -> Option<&Value> {
        self.asset(AssetKind::Champion, api_name)
    }

    pub fn asset_name(&self, kind: AssetKind, api_name: &str) -> String {
        self.asset(kind, api_name)
            .and_then(|record| {
                ["name", "displayName", "localizedName", "title"]
                    .into_iter()
                    .find_map(|key| record.get(key).and_then(Value::as_str))
            })
            .map_or_else(|| super::readable_api_name(api_name), str::to_owned)
    }

    fn board_champions<'a>(&self, guide: &'a Guide) -> Vec<&'a str> {
        let mut units: Vec<&Unit> = guide.final_comp.iter().collect();
        units.sort_by_key(|unit| unit.board_index.unwrap_or(u8::MAX));
        let mut seen: Vec<&str> = Vec::new();
        for api_name in units.iter().filter_map(|unit| unit.api_name.as_deref()) {
            if !seen.contains(&api_name) {
                seen.push(api_name);
            }
        }
        seen
    }

    pub fn team_code(&self, guide: &Guide) -> Option<String> {
        let champions = self.board_champions(guide);
        if champions.is_empty() {
            return None;
        }
        self.asset_team_code(&champions)
            .or_else(|| self.planner_team_code(&champions))
    }

    fn planner_team_code(&self, champions: &[&str]) -> Option<String> {
        let set_id = format!("TFTSet{}", self.set);
        self.planner
            .as_ref()?
            .encode(&set_id, champions.iter().copied())
    }

    fn asset_team_code(&self, champions: &[&str]) -> Option<String> {
        let mut slots = String::new();
        let mut count = 0;
        for &api_name in champions {
            let Some(code) = self.champion(api_name).and_then(planner_slot) else {
                continue;
            };
            slots.push_str(&code);
            count += 1;
            if count == 10 {
                break;
            }
        }
        if count == 0 {
            return None;
        }
        while slots.len() < 30 {
            slots.push('0');
        }
        Some(format!("02{slots}TFTSet{}", self.set))
    }

    pub fn team_names(&self, guide: &Guide) -> String {
        self.board_champions(guide)
            .into_iter()
            .map(|api_name| self.champion_name(api_name))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn champion_name(&self, api_name: &str) -> String {
        self.asset_name(AssetKind::Champion, api_name)
    }

    pub fn item_name(&self, api_name: &str) -> String {
        self.asset_name(AssetKind::Item, api_name)
    }

    pub fn trait_summary(&self, final_comp: &[Unit]) -> Vec<TraitCount> {
        summarize_traits(
            final_comp,
            &self.data.champions,
            &self.champion_index,
            &self.data.traits,
            &self.trait_index,
        )
    }

    pub fn guide_trait_summary(&self, guide: &Guide) -> Vec<TraitCount> {
        self.guide_trait_summaries
            .get(&guide_key(guide))
            .cloned()
            .unwrap_or_else(|| self.trait_summary(&guide.final_comp))
    }

    fn build_trait_summaries(&mut self) {
        for guide in &self.data.guides {
            let summary = summarize_traits(
                &guide.final_comp,
                &self.data.champions,
                &self.champion_index,
                &self.data.traits,
                &self.trait_index,
            );
            self.guide_trait_summaries.insert(guide_key(guide), summary);
        }
    }
}

impl Deref for TftLibrary {
    type Target = Snapshot;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

fn summarize_traits(
    final_comp: &[Unit],
    champions: &Value,
    champion_index: &AssetIndex,
    traits: &Value,
    trait_index: &AssetIndex,
) -> Vec<TraitCount> {
    let mut counts = HashMap::<String, usize>::new();
    for unit in final_comp {
        let Some(api_name) = unit.api_name.as_deref() else {
            continue;
        };
        let Some(champion) = champion_index.get(champions, api_name) else {
            continue;
        };
        if let Some(contributions) = champion.get("traitContributions") {
            super::collect_contributions(contributions, &mut counts);
        }
    }

    let mut result = Vec::new();
    for (api_name, count) in counts {
        let Some(record) = trait_index.get(traits, &api_name) else {
            continue;
        };
        let breakpoints = record
            .get("breakpoints")
            .map_or_default(super::read_breakpoints);
        if !breakpoints
            .into_iter()
            .any(|breakpoint| breakpoint <= count)
        {
            continue;
        }
        let label = ["name", "displayName", "localizedName", "title"]
            .into_iter()
            .find_map(|key| record.get(key).and_then(Value::as_str))
            .map_or_else(|| super::readable_api_name(&api_name), str::to_owned);
        result.push(TraitCount {
            api_name,
            label,
            count,
        });
    }
    result.sort_by(|a, b| b.count.cmp(&a.count).then(a.label.cmp(&b.label)));
    result.truncate(5);
    result
}

fn planner_slot(record: &Value) -> Option<String> {
    let value = record
        .as_object()?
        .iter()
        .find(|(key, _)| {
            let key = key.to_ascii_lowercase();
            key == "hexindex" || key.contains("planner")
        })?
        .1;
    match value {
        Value::Number(number) => Some(format!("{:03x}", number.as_u64()?)),
        Value::String(text)
            if !text.is_empty()
                && text.len() <= 3
                && text.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            Some(format!("{:0>3}", text.to_ascii_lowercase()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_library() -> TftLibrary {
        let guides = vec![
            Guide {
                id: Some("main-a".to_owned()),
                title: Some("Main A".to_owned()),
                is_public: true,
                main_champion: Some(json!({"apiName": "CHAMP_A", "cost": 4})),
                main_augment: Some(json!({"apiName": "AUGMENT_X"})),
                final_comp: vec![
                    Unit {
                        api_name: Some("CHAMP_A".to_owned()),
                        items: vec![json!({"apiName": "ITEM_X"})],
                        ..Default::default()
                    },
                    Unit {
                        api_name: Some("CHAMP_B".to_owned()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            Guide {
                id: Some("main-b".to_owned()),
                title: Some("Main B".to_owned()),
                is_public: true,
                main_champion: Some(json!({"apiName": "CHAMP_B", "cost": 3})),
                final_comp: vec![Unit {
                    api_name: Some("CHAMP_B".to_owned()),
                    items: vec![json!({"apiName": "ITEM_Y"})],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        let snapshot = Snapshot {
            guides,
            champions: std::sync::Arc::new(json!({"champions": [
                {"apiName": "CHAMP_A", "name": "Champion A", "traitContributions": [{"apiName": "TRAIT_A", "count": 1}]},
                {"apiName": "CHAMP_B", "name": "Champion B", "traitContributions": [{"apiName": "TRAIT_A", "count": 1}]}
            ]})),
            items: std::sync::Arc::new(json!({"items": [
                {"apiName": "ITEM_X", "name": "Item X"},
                {"apiName": "ITEM_Y", "name": "Item Y"}
            ]})),
            traits: std::sync::Arc::new(json!({"traits": [
                {"apiName": "TRAIT_A", "name": "Trait A", "breakpoints": [2, 4]}
            ]})),
        };
        TftLibrary::build(snapshot, 19)
    }

    #[test]
    fn team_code_comes_from_the_planner_data() {
        let mut library = sample_library();
        let guide = library.guides[0].clone();
        assert_eq!(library.team_code(&guide), None);

        let planner = json!({"TFTSet19": [
            {"character_id": "CHAMP_A", "display_name": "Champion A", "tier": 4, "team_planner_code": 0x358},
            {"character_id": "CHAMP_B", "display_name": "Champion B", "tier": 3, "team_planner_code": 0x01a}
        ]});
        library.set_planner(PlannerMap::from_value(&planner, "TFTSet19"));
        assert_eq!(
            library.team_code(&guide).as_deref(),
            Some("0235801a000000000000000000000000TFTSet19")
        );
    }

    #[test]
    fn looks_up_asset_names() {
        let library = sample_library();
        assert_eq!(library.champion_name("CHAMP_A"), "Champion A");
        assert_eq!(library.item_name("ITEM_X"), "Item X");
        assert!(library.champion("TRAIT_A").is_none());
    }

    #[test]
    fn indexed_trait_summary_uses_contributions_and_breakpoints() {
        let library = sample_library();
        let guide = &library.guides[0];
        let summary = library.trait_summary(&guide.final_comp);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].label, "Trait A");
        assert_eq!(summary[0].count, 2);
    }

    #[test]
    fn supports_keyed_asset_objects_as_well_as_api_name_records() {
        let value = json!({"champions": {"CHAMP_KEYED": {"name": "Keyed Champion"}}});
        let index = AssetIndex::build(&value);
        assert_eq!(
            index
                .get(&value, "CHAMP_KEYED")
                .and_then(|record| record.get("name"))
                .and_then(Value::as_str),
            Some("Keyed Champion")
        );
    }

    #[test]
    fn planner_slot_reads_the_hex_index() {
        assert_eq!(
            planner_slot(&json!({"hexIndex": "3FD"})).as_deref(),
            Some("3fd")
        );
        assert_eq!(
            planner_slot(&json!({"hexIndex": "40"})).as_deref(),
            Some("040")
        );
        assert_eq!(planner_slot(&json!({"hexIndex": ""})), None);
        assert_eq!(planner_slot(&json!({"name": "Elise"})), None);
    }

    #[test]
    fn team_code_uses_the_hex_index_and_skips_units_without_one() {
        let unit = |name: &str, board_index: u8| Unit {
            api_name: Some(name.to_owned()),
            board_index: Some(board_index),
            ..Default::default()
        };
        let guide = Guide {
            id: Some("g".to_owned()),
            is_public: true,
            final_comp: vec![unit("CHAMP_B", 0), unit("NO_CODE", 1), unit("CHAMP_A", 2)],
            ..Default::default()
        };
        let snapshot = Snapshot {
            guides: vec![guide.clone()],
            champions: std::sync::Arc::new(json!({"champions": [
                {"apiName": "CHAMP_A", "name": "Champion A", "hexIndex": "3FD"},
                {"apiName": "CHAMP_B", "name": "Champion B", "hexIndex": "418"},
                {"apiName": "NO_CODE", "name": "No Code", "hexIndex": ""}
            ]})),
            items: std::sync::Arc::new(json!({"items": []})),
            traits: std::sync::Arc::new(json!({"traits": []})),
        };
        let library = TftLibrary::build(snapshot, 19);
        assert_eq!(
            library.team_code(&guide).as_deref(),
            Some("024183fd000000000000000000000000TFTSet19")
        );
    }
}
