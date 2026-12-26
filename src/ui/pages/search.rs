use super::*;

pub(super) fn search(app: &mut App, ui: &mut Ui, q: &str, now: f64) {
    let pick = false;
    if let Some(section) = app.search_all_shown() {
        search_all(app, ui, q, section, pick, now);
        return;
    }
    let scope = app.scope_for(q);
    if shown_results(&app.search, q).is_none() {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);

    let current = app.playing_song();
    let play = |t: &Track| search_play(t, pick, &current);
    let Some(r) = shown_results(&app.search, q) else {
        return;
    };

    let mut show_all: Option<SearchSection> = None;
    let acts = &mut app.actions;

    let drag = &mut app.row_drag;
    let ids = |section: &str| egui::Id::unique(("search", section));

    let shelf = |name: &str| format!("s-{name}-{scope:?}-{q}");
    let tracks: Vec<&Track> = r.tracks.iter().filter(|t| rows.shows(t)).collect();

    let more = r.tracks_more.is_some();
    if !more
        && tracks.is_empty()
        && r.artists.is_empty()
        && r.albums.is_empty()
        && r.playlists.is_empty()
        && r.community.is_empty()
    {
        page_title(ui, crate::tr!("nav-no-results"));
        return;
    }
    ui.add_space(8.0);

    let top_card = |ui: &mut Ui, acts: &mut Vec<Action>| {
        if let Some(top) = r
            .artists
            .first()
            .filter(|a| a.title.eq_ignore_ascii_case(q.trim()))
        {
            top_result(ui, top, false, acts);
        } else if let Some(t) = tracks.first().copied() {
            let c = Card {
                title: t.title.clone(),
                subtitle: format!("{} • {}", tr!("ui-song"), t.artist_line()),
                thumbs: t.thumbs.clone(),
                target: Target::Song(t.clone()),
                round: false,
                links: t.artists.clone(),
            };
            top_result(ui, &c, pick, acts);
        }
    };
    let mut songs = |ui: &mut Ui, acts: &mut Vec<Action>| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if !pick && !tracks.is_empty() {
                    ui.set_min_height(38.0);
                }
                ui.label(RichText::new(crate::tr!("nav-songs")).font(theme::bold(24.0)));

                if !pick
                    && !tracks.is_empty()
                    && pill(ui, crate::tr!("ui-play"), Some(icon::PLAY), true).clicked()
                {
                    acts.push(Action::PlayFound(
                        tracks.iter().map(|&t| t.clone()).collect(),
                        0,
                    ));
                }

                if tracks.len() <= 4 && r.tracks_more.is_some() && show_all_pill(ui) {
                    show_all = Some(SearchSection::Songs);
                }
            });
            ui.add_space(8.0);
            let g = arrive::group(ui, "search-songs");
            for (i, t) in tracks.iter().copied().take(4).enumerate() {
                ui.push_id(i, |ui| {
                    row_drag::grip(ui, drag, ids("songs"), i, t);
                    let o = RowOpts {
                        pick,
                        ..rows.opts(t, None, false)
                    };
                    if arrive::item(ui, g, i, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                        acts.push(play(t));
                    }
                });
            }
            row_drag::carry(ui, drag, ids("songs"));
        });
    };

    if ui.available_width() >= TOP_RESULT_W + TOP_RESULT_GAP + SONGS_MIN_W {
        ui.horizontal_top(|ui| {
            top_card(ui, acts);
            ui.add_space(TOP_RESULT_GAP);
            songs(ui, acts);
        });
    } else {
        top_card(ui, acts);
        if !tracks.is_empty() || r.tracks_more.is_some() {
            ui.add_space(26.0);
            songs(ui, acts);
        }
    }
    card_row(
        ui,
        &shelf("artists"),
        crate::tr!("nav-artists"),
        &r.artists,
        acts,
    );
    card_row(
        ui,
        &shelf("albums"),
        crate::tr!("nav-albums"),
        &r.albums,
        acts,
    );
    if tracks.len() > 4 {
        ui.add_space(26.0);
        if search_heading(ui, crate::tr!("nav-more-songs"), r.tracks_more.is_some()) {
            show_all = Some(SearchSection::Songs);
        }
        ui.add_space(10.0);
        let g = arrive::group(ui, "search-more");
        for (i, t) in tracks.iter().copied().skip(4).enumerate() {
            ui.push_id(("more", i), |ui| {
                row_drag::grip(ui, drag, ids("more"), i, t);
                let o = RowOpts {
                    pick,
                    ..rows.opts(t, None, true)
                };
                if arrive::item(ui, g, i, 10.0, |ui| track_row(ui, t, &o, acts)).clicked() {
                    acts.push(play(t));
                }
            });
        }
        row_drag::carry(ui, drag, ids("more"));
    }
    card_row(
        ui,
        &shelf("pl"),
        crate::tr!("nav-playlists"),
        &r.playlists,
        acts,
    );
    card_row(
        ui,
        &shelf("community"),
        crate::tr!("nav-community-playlists"),
        &r.community,
        acts,
    );
    if show_all.is_some() {
        app.show_search_all(show_all);
    }
}

pub(super) fn search_play(t: &Track, pick: bool, current: &widgets::PlayingSong) -> Action {
    if pick {
        Action::Open(Target::Song(t.clone()))
    } else if current.is(&t.id) {
        Action::TogglePlay
    } else {
        Action::Open(Target::Song(t.clone()))
    }
}
