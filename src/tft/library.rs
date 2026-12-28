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
mod tests;
