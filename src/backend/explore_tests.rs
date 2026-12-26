use super::*;

fn card(title: &str, target: Target, artist_id: Option<&str>, subtitle: &str) -> Card {
    Card {
        title: title.into(),
        subtitle: subtitle.into(),
        thumbs: vec![],
        target,
        round: false,
        links: artist_id
            .map(|id| model::Link {
                name: "Artist".into(),
                id: Some(id.into()),
            })
            .into_iter()
            .collect(),
    }
}

#[test]
fn new_releases_only_include_preferred_artists_and_deduplicate() {
    let album =
        |id: &str, artist_id: &str| card(id, Target::Album(id.into()), Some(artist_id), "Album");
    let albums = vec![
        album("obscure", "other"),
        album("favorite-release", "favorite"),
        album("first-release", "favorite"),
        album("second-release", "favorite"),
        album("first-release", "favorite"),
    ];
    let found = preferred_new_albums(&albums, &["favorite".into()]);
    assert_eq!(
        found.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
        ["favorite-release", "first-release", "second-release"]
    );
}
