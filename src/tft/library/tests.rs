use super::*;
use serde_json::json;

fn sample_library() -> TftLibrary {
    let guides = vec![
        Guide {
            id: Some("main-a".to_owned()),
            title: Some("Main A".to_owned()),
            is_public: true,
            main_champion: Some(json!({"apiName": "CHAMP_A", "cost": 4})),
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
