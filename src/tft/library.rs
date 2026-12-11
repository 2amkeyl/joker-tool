use std::collections::{HashMap, HashSet};
use std::ops::Deref;

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::SystemTime;

use super::teamcode::PlannerMap;
use super::{Guide, Snapshot, TraitCount, Unit, guide_key, value_api_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Champion,
    Item,
    Trait,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TftLibraryStats {
    pub guides: usize,
    pub champions: usize,
    pub items: usize,
    pub traits: usize,
}

#[derive(Clone, Debug)]
enum PathSegment {
    Key(String),
    Index(usize),
}

#[derive(Clone, Default)]
struct AssetIndex {
    paths: HashMap<String, Vec<PathSegment>>,
    record_count: usize,
}

impl AssetIndex {
    fn build(root: &Value) -> Self {
        let mut explicit = HashMap::new();
        let mut keyed = HashMap::new();
        let mut path = Vec::new();
        collect_asset_paths(root, &mut path, false, &mut explicit, &mut keyed);

        let record_count = if explicit.is_empty() {
            keyed.len()
        } else {
            explicit.len()
        };
        keyed.extend(explicit);
        Self {
            paths: keyed,
            record_count,
        }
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

    fn len(&self) -> usize {
        self.record_count
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.paths.keys().cloned().collect();
        names.sort_unstable();
        names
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
    pub version: String,
    pub fetched_at: String,
    champion_index: AssetIndex,
    item_index: AssetIndex,
    trait_index: AssetIndex,
    comp_index: HashMap<String, usize>,
    guides_by_main_champion: HashMap<String, Vec<usize>>,
    guides_by_champion: HashMap<String, Vec<usize>>,
    guides_by_item: HashMap<String, Vec<usize>>,
    guides_by_augment: HashMap<String, Vec<usize>>,
    guides_by_trait: HashMap<String, Vec<usize>>,
    guide_trait_summaries: HashMap<String, Vec<TraitCount>>,
    planner: Option<PlannerMap>,
}

impl TftLibrary {
    pub fn build(data: Snapshot, set: u32) -> Self {
        let champion_index = AssetIndex::build(&data.champions);
        let item_index = AssetIndex::build(&data.items);
        let trait_index = AssetIndex::build(&data.traits);

        let mut library = Self {
            version: snapshot_version(&data, set),
            fetched_at: chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).to_rfc3339(),
            set,
            data,
            champion_index,
            item_index,
            trait_index,
            comp_index: HashMap::new(),
            guides_by_main_champion: HashMap::new(),
            guides_by_champion: HashMap::new(),
            guides_by_item: HashMap::new(),
            guides_by_augment: HashMap::new(),
            guides_by_trait: HashMap::new(),
            guide_trait_summaries: HashMap::new(),
            planner: None,
        };
        library.build_guide_indexes();
        library
    }

    pub fn set_planner(&mut self, planner: Option<PlannerMap>) {
        self.planner = planner;
    }

    pub fn stats(&self) -> TftLibraryStats {
        TftLibraryStats {
            guides: self.data.guides.len(),
            champions: self.champion_index.len(),
            items: self.item_index.len(),
            traits: self.trait_index.len(),
        }
    }

    pub fn asset(&self, kind: AssetKind, api_name: &str) -> Option<&Value> {
        match kind {
            AssetKind::Champion => self.champion_index.get(&self.data.champions, api_name),
            AssetKind::Item => self.item_index.get(&self.data.items, api_name),
            AssetKind::Trait => self.trait_index.get(&self.data.traits, api_name),
        }
    }

    pub fn champion(&self, api_name: &str) -> Option<&Value> {
        self.asset(AssetKind::Champion, api_name)
    }

    pub fn asset_names(&self, kind: AssetKind) -> Vec<String> {
        match kind {
            AssetKind::Champion => self.champion_index.names(),
            AssetKind::Item => self.item_index.names(),
            AssetKind::Trait => self.trait_index.names(),
        }
    }

    pub fn asset_name(&self, kind: AssetKind, api_name: &str) -> String {
        self.asset(kind, api_name)
            .and_then(|record| {
                ["name", "displayName", "localizedName", "title"]
                    .into_iter()
                    .find_map(|key| record.get(key).and_then(Value::as_str))
            })
            .map(str::to_owned)
            .unwrap_or_else(|| super::readable_api_name(api_name))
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

    pub fn trait_name(&self, api_name: &str) -> String {
        self.asset_name(AssetKind::Trait, api_name)
    }

    pub fn guide_by_key(&self, key: &str) -> Option<&Guide> {
        self.comp_index
            .get(key)
            .and_then(|index| self.data.guides.get(*index))
    }

    pub fn guides_for_main_champion<'a>(
        &'a self,
        api_name: &str,
    ) -> impl Iterator<Item = &'a Guide> + 'a {
        self.guides_by_main_champion
            .get(api_name)
            .into_iter()
            .flatten()
            .filter_map(|index| self.data.guides.get(*index))
    }

    pub fn guides_using_champion<'a>(
        &'a self,
        api_name: &str,
    ) -> impl Iterator<Item = &'a Guide> + 'a {
        self.guides_by_champion
            .get(api_name)
            .into_iter()
            .flatten()
            .filter_map(|index| self.data.guides.get(*index))
    }

    pub fn guides_using_item<'a>(&'a self, api_name: &str) -> impl Iterator<Item = &'a Guide> + 'a {
        self.guides_by_item
            .get(api_name)
            .into_iter()
            .flatten()
            .filter_map(|index| self.data.guides.get(*index))
    }

    pub fn guides_using_augment<'a>(
        &'a self,
        api_name: &str,
    ) -> impl Iterator<Item = &'a Guide> + 'a {
        self.guides_by_augment
            .get(api_name)
            .into_iter()
            .flatten()
            .filter_map(|index| self.data.guides.get(*index))
    }

    pub fn guides_with_trait<'a>(&'a self, api_name: &str) -> impl Iterator<Item = &'a Guide> + 'a {
        self.guides_by_trait
            .get(api_name)
            .into_iter()
            .flatten()
            .filter_map(|index| self.data.guides.get(*index))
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

    fn build_guide_indexes(&mut self) {
        for (index, guide) in self.data.guides.iter().enumerate() {
            self.comp_index.entry(guide_key(guide)).or_insert(index);
            if let Some(id) = guide.id.as_deref().filter(|value| !value.trim().is_empty()) {
                self.comp_index.entry(format!("id:{id}")).or_insert(index);
            }
            if let Some(slug) = guide
                .comp_slug
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                self.comp_index
                    .entry(format!("slug:{slug}"))
                    .or_insert(index);
            }

            let mut champion_names = HashSet::new();
            if let Some(main) = guide.main_champion.as_ref().and_then(value_api_name) {
                self.guides_by_main_champion
                    .entry(main.to_owned())
                    .or_default()
                    .push(index);
                champion_names.insert(main.to_owned());
            }

            let mut item_names = HashSet::new();
            let mut augment_names = HashSet::new();
            for unit in guide
                .final_comp
                .iter()
                .chain(&guide.early_comp)
                .chain(&guide.level_up_units)
                .chain(&guide.max_cap)
                .chain(&guide.alt_builds)
            {
                if let Some(api_name) = unit.api_name.as_deref() {
                    champion_names.insert(api_name.to_owned());
                }
                for item in &unit.items {
                    if let Some(api_name) = value_api_name(item) {
                        item_names.insert(api_name.to_owned());
                    }
                }
            }

            for value in guide.main_item.iter().chain(guide.carousel.iter()) {
                if let Some(api_name) = value_api_name(value) {
                    item_names.insert(api_name.to_owned());
                }
            }
            for value in guide.main_augment.iter().chain(guide.augments.iter()) {
                if let Some(api_name) = value_api_name(value) {
                    augment_names.insert(api_name.to_owned());
                }
            }

            for api_name in champion_names {
                self.guides_by_champion
                    .entry(api_name)
                    .or_default()
                    .push(index);
            }
            for api_name in item_names {
                self.guides_by_item.entry(api_name).or_default().push(index);
            }
            for api_name in augment_names {
                self.guides_by_augment
                    .entry(api_name)
                    .or_default()
                    .push(index);
            }

            let guide_id = guide_key(guide);
            let trait_summary = self.trait_summary(&guide.final_comp);
            self.guide_trait_summaries.insert(guide_id, trait_summary);

            let trait_names = active_trait_names(
                &guide.final_comp,
                &self.data.champions,
                &self.champion_index,
                &self.data.traits,
                &self.trait_index,
            );
            for api_name in trait_names {
                self.guides_by_trait
                    .entry(api_name)
                    .or_default()
                    .push(index);
            }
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
            .map(super::read_breakpoints)
            .unwrap_or_default();
        let active_breakpoint = breakpoints
            .into_iter()
            .filter(|breakpoint| *breakpoint <= count)
            .max();
        let Some(active_breakpoint) = active_breakpoint else {
            continue;
        };
        let label = ["name", "displayName", "localizedName", "title"]
            .into_iter()
            .find_map(|key| record.get(key).and_then(Value::as_str))
            .map(str::to_owned)
            .unwrap_or_else(|| super::readable_api_name(&api_name));
        result.push(TraitCount {
            api_name,
            label,
            count,
            active_breakpoint: Some(active_breakpoint),
        });
    }
    result.sort_by(|a, b| b.count.cmp(&a.count).then(a.label.cmp(&b.label)));
    result.truncate(5);
    result
}

fn active_trait_names(
    final_comp: &[Unit],
    champions: &Value,
    champion_index: &AssetIndex,
    traits: &Value,
    trait_index: &AssetIndex,
) -> HashSet<String> {
    let mut counts = HashMap::<String, usize>::new();
    for unit in final_comp {
        let Some(api_name) = unit.api_name.as_deref() else {
            continue;
        };
        if let Some(champion) = champion_index.get(champions, api_name)
            && let Some(contributions) = champion.get("traitContributions")
        {
            super::collect_contributions(contributions, &mut counts);
        }
    }

    counts
        .into_iter()
        .filter_map(|(api_name, count)| {
            let record = trait_index.get(traits, &api_name)?;
            let active = record
                .get("breakpoints")
                .map(super::read_breakpoints)
                .unwrap_or_default()
                .into_iter()
                .any(|breakpoint| breakpoint <= count);
            active.then_some(api_name)
        })
        .collect()
}

fn snapshot_version(snapshot: &Snapshot, set: u32) -> String {
    let payload = serde_json::to_vec(&(
        &snapshot.guides,
        &*snapshot.champions,
        &*snapshot.items,
        &*snapshot.traits,
    ))
    .unwrap_or_default();
    let digest = Sha256::digest(payload);
    format!("set-{set}-{:x}", digest)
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
        let guide = library.guide_by_key("id:main-a").unwrap().clone();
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
    fn builds_indexes_for_assets_and_guides() {
        let library = sample_library();
        assert_eq!(library.champion_name("CHAMP_A"), "Champion A");
        assert_eq!(library.item_name("ITEM_X"), "Item X");
        assert_eq!(library.trait_name("TRAIT_A"), "Trait A");
        assert_eq!(
            library.guide_by_key("id:main-a").unwrap().title.as_deref(),
            Some("Main A")
        );
        assert_eq!(library.guides_for_main_champion("CHAMP_A").count(), 1);
        assert_eq!(library.guides_using_champion("CHAMP_B").count(), 2);
        assert_eq!(library.guides_using_item("ITEM_X").count(), 1);
        assert_eq!(library.guides_using_augment("AUGMENT_X").count(), 1);

        assert_eq!(library.guides_with_trait("TRAIT_A").count(), 1);
        assert!(library.champion("TRAIT_A").is_none());
    }

    #[test]
    fn asset_options_expose_real_asset_ids_without_nested_trait_contributions() {
        let library = sample_library();
        let champions = library.asset_names(AssetKind::Champion);
        let items = library.asset_names(AssetKind::Item);
        assert!(champions.contains(&"CHAMP_A".to_owned()));
        assert!(champions.contains(&"CHAMP_B".to_owned()));
        assert!(!champions.contains(&"TRAIT_A".to_owned()));
        assert!(items.contains(&"ITEM_X".to_owned()));
        assert!(items.contains(&"ITEM_Y".to_owned()));
    }

    #[test]
    fn indexed_trait_summary_uses_contributions_and_breakpoints() {
        let library = sample_library();
        let guide = library.guide_by_key("id:main-a").unwrap();
        let summary = library.trait_summary(&guide.final_comp);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].label, "Trait A");
        assert_eq!(summary[0].count, 2);
        assert_eq!(summary[0].active_breakpoint, Some(2));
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
    fn version_is_stable_and_changes_when_snapshot_changes() {
        let original = sample_library();
        let same = sample_library();
        assert_eq!(original.version, same.version);

        let mut changed = (*original.data.champions).clone();
        changed["champions"][0]["name"] = json!("Changed Name");
        let changed_snapshot = Snapshot {
            guides: original.guides.clone(),
            champions: std::sync::Arc::new(changed),
            items: original.items.clone(),
            traits: original.traits.clone(),
        };
        let changed_library = TftLibrary::build(changed_snapshot, 19);
        assert_ne!(original.version, changed_library.version);
    }

    #[test]
    fn library_stats_report_indexed_assets() {
        let stats = sample_library().stats();
        assert_eq!(stats.guides, 2);
        assert_eq!(stats.champions, 2);
        assert_eq!(stats.items, 2);
        assert_eq!(stats.traits, 1);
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
