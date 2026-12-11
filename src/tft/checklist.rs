use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Guide, guide_key, value_api_name};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CompChecklist {
    pub units: HashMap<String, UnitChecklist>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UnitChecklist {
    pub acquired: bool,
    pub completed_items: HashSet<String>,
}

fn requirements(guide: &Guide) -> HashMap<String, HashSet<String>> {
    let mut result = HashMap::new();
    for unit in &guide.final_comp {
        let Some(champion_api_name) = unit.api_name.as_deref() else {
            continue;
        };
        let items = unit
            .items
            .iter()
            .filter_map(value_api_name)
            .map(str::to_owned);
        result
            .entry(champion_api_name.to_owned())
            .or_insert_with(HashSet::new)
            .extend(items);
    }
    result
}

fn reconcile(checklist: &mut CompChecklist, required: HashMap<String, HashSet<String>>) {
    checklist
        .units
        .retain(|api_name, _| required.contains_key(api_name));
    for (api_name, required_items) in required {
        let unit = checklist.units.entry(api_name).or_default();
        unit.completed_items
            .retain(|item_name| required_items.contains(item_name));
    }
}

pub(crate) fn reconcile_for_guide(checklist: &mut CompChecklist, guide: &Guide) {
    reconcile(checklist, requirements(guide));
}

pub(crate) fn reconcile_library(saved: &mut HashMap<String, CompChecklist>, guides: &[Guide]) {
    let guide_index: HashMap<String, &Guide> = guides
        .iter()
        .map(|guide| (guide_key(guide), guide))
        .collect();
    saved.retain(|key, checklist| {
        if let Some(guide) = guide_index.get(key) {
            reconcile(checklist, requirements(guide));
            true
        } else {
            false
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tft::Unit;

    #[test]
    fn reconciliation_keeps_matching_progress_and_adds_new_requirements_unchecked() {
        let original = Guide {
            id: Some("guide-53".to_owned()),
            final_comp: vec![
                Unit {
                    api_name: Some("Champion_A".to_owned()),
                    items: vec![
                        serde_json::json!({"apiName": "Item_A"}),
                        serde_json::json!({"apiName": "Item_B"}),
                    ],
                    ..Default::default()
                },
                Unit {
                    api_name: Some("Champion_B".to_owned()),
                    items: vec![serde_json::json!({"apiName": "Item_C"})],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut checklist = CompChecklist::default();
        reconcile_for_guide(&mut checklist, &original);
        checklist.units.get_mut("Champion_A").unwrap().acquired = true;
        checklist
            .units
            .get_mut("Champion_A")
            .unwrap()
            .completed_items
            .extend(["Item_A".to_owned(), "Item_B".to_owned()]);
        checklist.units.get_mut("Champion_B").unwrap().acquired = true;

        let updated = Guide {
            final_comp: vec![
                Unit {
                    api_name: Some("Champion_A".to_owned()),
                    items: vec![
                        serde_json::json!({"apiName": "Item_B"}),
                        serde_json::json!({"apiName": "Item_D"}),
                    ],
                    ..Default::default()
                },
                Unit {
                    api_name: Some("Champion_C".to_owned()),
                    ..Default::default()
                },
            ],
            ..original.clone()
        };
        reconcile_for_guide(&mut checklist, &updated);

        assert!(checklist.units["Champion_A"].acquired);
        assert!(
            checklist.units["Champion_A"]
                .completed_items
                .contains("Item_B")
        );
        assert!(
            !checklist.units["Champion_A"]
                .completed_items
                .contains("Item_A")
        );
        assert!(
            !checklist.units["Champion_A"]
                .completed_items
                .contains("Item_D")
        );
        assert!(!checklist.units.contains_key("Champion_B"));
        assert!(!checklist.units["Champion_C"].acquired);
    }

    #[test]
    fn library_refresh_prunes_removed_guides_without_creating_empty_checklists() {
        let mut saved = HashMap::new();
        saved.insert(
            "id:removed".to_owned(),
            CompChecklist {
                units: HashMap::from([(
                    "Champion_A".to_owned(),
                    UnitChecklist {
                        acquired: true,
                        completed_items: HashSet::new(),
                    },
                )]),
            },
        );
        saved.insert(
            "id:kept".to_owned(),
            CompChecklist {
                units: HashMap::from([(
                    "Champion_B".to_owned(),
                    UnitChecklist {
                        acquired: true,
                        completed_items: HashSet::new(),
                    },
                )]),
            },
        );
        let guides = [Guide {
            id: Some("kept".to_owned()),
            final_comp: vec![Unit {
                api_name: Some("Champion_B".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        }];

        reconcile_library(&mut saved, &guides);
        assert!(!saved.contains_key("id:removed"));
        assert!(saved["id:kept"].units["Champion_B"].acquired);
        assert_eq!(saved.len(), 1);
    }

    #[test]
    fn guide_variants_have_independent_checklists() {
        let first = Guide {
            id: Some("variant-a".to_owned()),
            final_comp: vec![Unit {
                api_name: Some("Champion_A".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let second = Guide {
            id: Some("variant-b".to_owned()),
            ..first.clone()
        };
        let mut saved = HashMap::new();
        let mut first_state = CompChecklist::default();
        reconcile_for_guide(&mut first_state, &first);
        first_state.units.get_mut("Champion_A").unwrap().acquired = true;
        saved.insert(guide_key(&first), first_state);
        let mut second_state = CompChecklist::default();
        reconcile_for_guide(&mut second_state, &second);
        saved.insert(guide_key(&second), second_state);
        assert!(saved["id:variant-a"].units["Champion_A"].acquired);
        assert!(!saved["id:variant-b"].units["Champion_A"].acquired);
    }
}
