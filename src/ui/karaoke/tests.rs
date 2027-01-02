use super::*;

#[test]
fn slots_are_rewritten_in_place() {
    let ctx = egui::Context::default();
    let img = |w: usize, h: usize| ColorImage::filled([w, h], Color32::WHITE);
    let mut g = Glow::default();
    let a = g.upload(&ctx, None, img(100, 40), "t");
    assert_eq!(a.size, [128, 64]);
    let id = a.tex.id();

    let b = g.upload(&ctx, Some(a), img(60, 30), "t");
    assert_eq!((b.tex.id(), b.used), (id, [60, 30]));
    assert_eq!(b.uv().max, pos2(60.0 / 128.0, 30.0 / 64.0));
    let c = g.upload(&ctx, Some(b), img(120, 60), "t");
    assert_eq!(c.tex.id(), id);

    let d = g.upload(&ctx, Some(c), img(300, 40), "t");
    assert_ne!(d.tex.id(), id);
    assert_eq!(g.spare.len(), 1);
    let e = g.upload(&ctx, None, img(90, 50), "t");
    assert_eq!(e.tex.id(), id);

    let f = g.upload(&ctx, Some(d), img(10, 10), "t");
    assert_eq!(f.size, [64, 64]);
}

#[test]
fn bezier_matches_css_ease() {
    assert!((EASE.at(0.5) - 0.8024).abs() < 0.002);
    assert!((EASE.at(0.25) - 0.4094).abs() < 0.002);
    assert!((EASE_IN.at(0.5) - 0.3153).abs() < 0.002);
    assert_eq!(EASE.at(0.0), 0.0);
    assert_eq!(EASE.at(1.0), 1.0);
}

#[test]
fn parts_split_on_spaces_with_prorated_time() {
    let p = Part {
        start: 1000,
        dur: 1000,
        text: "ab cd".into(),
        bg: false,
    };
    let t = split_part(&p);
    assert_eq!(t.len(), 3);
    assert!((t[0].start - 1.0).abs() < 1e-9 && (t[0].dur - 0.5).abs() < 1e-9);
    assert!(t[1].space);
    assert!((t[2].start - 1.5).abs() < 1e-9);
}

#[test]
fn rtl_lines_run_from_the_right() {
    let mut fonts =
        egui::epaint::text::Fonts::new(Default::default(), egui::FontDefinitions::default());
    let mut fv = fonts.with_pixels_per_point(1.0);
    let font = FontId::proportional(20.0);
    let line = |text: &str| {
        line_synced_parts(&Line {
            start: 0,
            dur: 1000,
            text: text.into(),
            ..Default::default()
        })
        .iter()
        .flat_map(split_part)
        .collect::<Vec<_>>()
    };
    let x = |f: &Flow, word: &str| f.words.iter().find(|w| w.text == word).unwrap().pos.x;

    let f = flow(
        &mut fv,
        line("שלום עולם hello world"),
        &font,
        1000.0,
        27.0,
        Align::Right,
        true,
        0.0,
        0.0,
    );
    assert!(x(&f, "שלום") > x(&f, "עולם"));
    assert!(x(&f, "עולם") > x(&f, "world"));
    assert!(x(&f, "world") > x(&f, "hello"));

    let f = flow(
        &mut fv,
        line("my song שלום עולם remix"),
        &font,
        1000.0,
        27.0,
        Align::Left,
        false,
        0.0,
        0.0,
    );
    assert!(
        x(&f, "song") < x(&f, "עולם")
            && x(&f, "עולם") < x(&f, "שלום")
            && x(&f, "שלום") < x(&f, "remix")
    );

    let f = flow(
        &mut fv,
        line(&"word ".repeat(40)),
        &font,
        300.0,
        27.0,
        Align::Left,
        false,
        0.0,
        0.0,
    );
    assert!(f.height > 27.0 && f.words.iter().all(|w| w.pos.x + w.w <= 300.0 + 0.5));
}

#[test]
#[ignore]
fn rtl_word_positions() {
    let ctx = shot_ctx();
    let font = crate::theme::semibold(26.0);
    for (a, b) in [("אבג", "דהו"), ("عمر", "دياب")] {
        let text = format!("{a} {b}");
        let mean = |g: &Galley, w: &str| {
            let xs: Vec<f32> = g
                .rows
                .iter()
                .flat_map(|r| r.row.glyphs.iter())
                .filter(|gl| w.contains(gl.chr))
                .map(|gl| gl.pos.x)
                .collect();
            xs.iter().sum::<f32>() / xs.len().max(1) as f32
        };
        let (before, after) = ctx.fonts_mut(|f| {
            (
                f.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE),
                f.layout_job(crate::bidi::job(&text, font.clone(), Color32::WHITE)),
            )
        });
        println!(
            "{text}: before first word x {:.0}, second {:.0} | after first {:.0}, second {:.0}",
            mean(&before, a),
            mean(&before, b),
            mean(&after, a),
            mean(&after, b)
        );
        assert!(
            mean(&after, a) > mean(&after, b),
            "{text}: the first word should be on the right"
        );
    }
}

#[test]
fn paused_lyrics_stop_asking_for_frames() {
    let ctx = shot_ctx();
    let words = |at: i32| {
        (0..4)
            .map(|k| Part {
                start: at + k * 1000,
                dur: 900,
                text: format!("word{k} "),
                bg: false,
            })
            .collect::<Vec<_>>()
    };
    let lines: Vec<Line> = (0..6)
        .map(|i| Line {
            start: i * 4000,
            dur: 3900,
            text: "word0 word1 word2 word3".into(),
            parts: words(i * 4000),
            ..Default::default()
        })
        .collect();
    let lyrics = Lyrics {
        lines,
        sync: Sync::Line,
        provider: crate::lyrics::Provider::LrclibSynced,
        language: None,
        songwriters: vec![],
    };
    let style: &'static LyricStyle = Box::leak(Box::new(LyricStyle::default()));
    let mut view = View::default();

    let mut frame = |now: f64, t: f64, playing: bool| {
        let input = egui::RawInput {
            time: Some(now),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut animating = false;
        let mut out = ctx.run_ui(input, |ui| {
            let f = Frame {
                lyrics: &lyrics,
                key: 1,
                t,
                playing,
                now,
                rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 500.0)),
                style,
                accent: Color32::RED,
                centered: false,
                own: Own::default(),
                fullscreen: false,
                glass_chip: None,
                quick_scroll: false,
                soft: false,
            };
            animating = view.show(ui, f).animating;
        });
        out.textures_delta.clear();
        let delay = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(std::time::Duration::MAX, |v| v.repaint_delay);
        animating || delay < std::time::Duration::from_millis(500)
    };

    let (mut now, t) = (100.0, 5.45);
    for k in 0..90 {
        frame(now, 4.0 + k as f64 / 60.0, true);
        now += 1.0 / 60.0;
    }
    let mut busy = true;
    for _ in 0..240 {
        busy = frame(now, t, false);
        now += 1.0 / 60.0;
    }
    assert!(!busy, "still asking for frames 4 s after pausing");

    for gap in [0.7, 2.0, 2.0, 5.0, 0.3, 2.0] {
        now += gap;
        assert!(
            !frame(now, t, false),
            "a frame {gap} s after the last one started animating again"
        );
    }
}

#[test]
fn a_finger_scrolls_the_lyrics_and_a_tap_still_seeks() {
    use egui::{Event, Modifiers, PointerButton, TouchDeviceId, TouchId, TouchPhase};
    let ctx = shot_ctx();
    let lines: Vec<Line> = (0..30)
        .map(|i| Line {
            start: i * 4000,
            dur: 3900,
            text: format!("line {i}"),
            ..Default::default()
        })
        .collect();
    let lyrics = Lyrics {
        lines,
        sync: Sync::Line,
        provider: crate::lyrics::Provider::LrclibSynced,
        language: None,
        songwriters: vec![],
    };
    let style: &'static LyricStyle = Box::leak(Box::new(LyricStyle::default()));
    let mut view = View::default();
    let mut now = 100.0;
    let touch = |phase, pos| Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(1),
        phase,
        pos,
        force: None,
    };
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };

    let mut frame = |view: &mut View, events: Vec<Event>| {
        let input = egui::RawInput {
            time: Some(now),
            predicted_dt: 1.0 / 60.0,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        now += 1.0 / 60.0;
        let mut seek = None;
        let mut out = ctx.run_ui(input, |ui| {
            let f = Frame {
                lyrics: &lyrics,
                key: 1,
                t: 0.5,
                playing: false,
                now,
                rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 500.0)),
                style,
                accent: Color32::RED,
                centered: false,
                own: Own::default(),
                fullscreen: false,
                glass_chip: None,
                quick_scroll: false,
                soft: false,
            };
            seek = view.show(ui, f).seek;
        });
        out.textures_delta.clear();
        seek
    };

    frame(
        &mut view,
        vec![
            touch(TouchPhase::Start, pos2(700.0, 550.0)),
            touch(TouchPhase::End, pos2(700.0, 550.0)),
        ],
    );
    frame(&mut view, vec![]);
    let top = view.scroll_top;

    let mut at = pos2(300.0, 400.0);
    frame(
        &mut view,
        vec![
            touch(TouchPhase::Start, at),
            Event::PointerMoved(at),
            press(at, true),
        ],
    );
    for _ in 0..10 {
        at.y -= 20.0;
        frame(
            &mut view,
            vec![touch(TouchPhase::Move, at), Event::PointerMoved(at)],
        );
    }
    let dragged = view.scroll_top - top;
    assert!((150.0..=210.0).contains(&dragged), "dragged {dragged}");
    frame(
        &mut view,
        vec![
            press(at, false),
            touch(TouchPhase::End, at),
            Event::PointerGone,
        ],
    );
    let let_go = view.scroll_top;
    for _ in 0..10 {
        frame(&mut view, vec![]);
    }
    assert!(
        view.scroll_top > let_go + 10.0,
        "didn't coast: {let_go} → {}",
        view.scroll_top
    );
    for _ in 0..120 {
        frame(&mut view, vec![]);
    }
    assert_eq!(view.coast, 0.0, "still coasting");

    let tap = pos2(100.0, 250.0);
    frame(
        &mut view,
        vec![
            touch(TouchPhase::Start, tap),
            Event::PointerMoved(tap),
            press(tap, true),
        ],
    );
    let seek = frame(
        &mut view,
        vec![press(tap, false), touch(TouchPhase::End, tap)],
    );
    assert!(seek.is_some(), "a tap didn't seek");
}

fn shot_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx, "Inter", &[]);
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
    }
    ctx
}

fn blit(
    img: &mut image::RgbaImage,
    atlas: &ColorImage,
    at: Pos2,
    g: &Galley,
    rgb: [u8; 3],
    clip: (f32, f32),
) {
    let (w, h) = (img.width() as i64, img.height() as i64);
    for row in &g.rows {
        for gl in &row.row.glyphs {
            let uv = gl.uv_rect;
            if uv.is_nothing() {
                continue;
            }
            let o = at + row.pos.to_vec2() + gl.pos.to_vec2() + uv.offset;
            for (dy, ty) in (uv.min[1]..uv.max[1]).enumerate() {
                for (dx, tx) in (uv.min[0]..uv.max[0]).enumerate() {
                    let a =
                        atlas.pixels[ty as usize * atlas.size[0] + tx as usize].a() as f32 / 255.0;
                    let (x, y) = (
                        (o.x + dx as f32).round() as i64,
                        (o.y + dy as f32).round() as i64,
                    );
                    if a <= 0.0
                        || x < 0
                        || y < 0
                        || x >= w
                        || y >= h
                        || (y as f32) < clip.0
                        || (y as f32) >= clip.1
                    {
                        continue;
                    }
                    let p = img.get_pixel_mut(x as u32, y as u32);
                    for c in 0..3 {
                        p[c] = (p[c] as f32 * (1.0 - a) + rgb[c] as f32 * a) as u8;
                    }
                }
            }
        }
    }
}

#[test]
#[ignore]
fn system_fonts_cover_scripts_the_list_lacks() {
    let font = FontId::proportional(30.0);
    let text = "हिजोमै";
    let without = egui::Context::default();
    without
        .run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    assert!(
        !without.fonts_mut(|f| f.has_glyphs(&font, text)),
        "egui's own fonts have no Devanagari"
    );
    let with = egui::Context::default();
    with.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    with.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let g = with.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), Color32::WHITE));
    assert!(
        with.fonts_mut(|f| f.has_glyphs(&font, text)),
        "the system's fallback found no font"
    );
    println!("laid out {} wide", g.size().x);
}

#[test]
#[ignore]
fn devanagari_png() {
    use crate::preset::Weight;
    let ctx = shot_ctx();
    let lyric = "एक त हिजोमै खेर गइगो, आज नि अबेर भइसक्यो";
    let mut rows = Vec::new();
    for name in [
        "Inter",
        "DM Sans",
        "Google Sans Flex",
        "Figtree",
        "Instrument Sans",
        "Segoe UI Variable",
    ] {
        for weight in [Weight::Regular, Weight::Semibold, Weight::Bold] {
            let font = crate::theme::lyric_font_for(name, weight, 30.0, lyric);
            let g = ctx.fonts_mut(|f| f.layout_no_wrap(lyric.into(), font.clone(), Color32::WHITE));
            let glyphs = g.rows.iter().map(|r| r.row.glyphs.len()).sum::<usize>();
            let has = ctx.fonts_mut(|f| f.has_glyphs(&font, "एकतहिजोमैखेरगइ"));
            println!(
                "{name}: family {:?}, {} wide, {glyphs} glyphs, has_glyphs {has}",
                font.family,
                g.size().x
            );
            rows.push(g);
        }
    }
    let atlas = ctx.fonts(|f| f.image());
    let mut img = image::RgbaImage::from_pixel(
        1000,
        50 * rows.len() as u32 + 20,
        image::Rgba([24, 22, 30, 255]),
    );
    let h = img.height() as f32;
    for (i, g) in rows.iter().enumerate() {
        blit(
            &mut img,
            &atlas,
            pos2(20.0, 10.0 + 50.0 * i as f32),
            g,
            [242, 240, 245],
            (0.0, h),
        );
    }
    img.save(std::env::var("YTM_SHOT").unwrap_or_else(|_| "devanagari.png".into()))
        .unwrap();
}

#[test]
#[ignore]
fn paging_before_after_png() {
    let ctx = shot_ctx();
    let lyric = "And I keep on running down the same old road that takes me back to you every single night, \
            through the rain and the lights of a city that never learned your name, and I still hear you calling out to me";
    let (width, view_h, font) = (
        470.0,
        230.0,
        crate::theme::lyric_font_for("Inter", crate::preset::Weight::Bold, 30.0, lyric),
    );
    let lh = 30.0 * 1.333;
    let toks = line_synced_parts(&Line {
        start: 0,
        dur: 1000,
        text: lyric.into(),
        ..Default::default()
    })
    .iter()
    .flat_map(split_part)
    .collect();
    let (words, galleys) = ctx.fonts_mut(|f| {
        let fl = flow(f, toks, &font, width, lh, Align::Left, false, 0.0, 0.0);
        let gs: Vec<Arc<Galley>> = fl
            .words
            .iter()
            .map(|w| f.layout_no_wrap(w.text.clone(), font.clone(), Color32::WHITE))
            .collect();
        (fl.words, gs)
    });
    let labels = ctx.fonts_mut(|f| {
        [
            "Before (0.2.28): the 6th row is being sung, off the bottom",
            "After: the view pages down with it",
        ]
        .map(|t| f.layout_no_wrap(t.into(), crate::theme::semibold(16.0), Color32::WHITE))
    });
    let atlas = ctx.fonts(|f| f.image());
    let sung_row = 5.0;
    let y_row = sung_row * lh;

    let tops = [0.0f32, (y_row + lh * 2.0 - view_h).max(0.0)];
    let (col, pad) = (width + 70.0, 30.0);
    let (iw, ih) = ((col * 2.0) as u32, (view_h + 110.0) as u32);
    let mut img = image::RgbaImage::from_pixel(iw, ih, image::Rgba([24, 22, 30, 255]));
    for (k, top) in tops.iter().enumerate() {
        let x0 = pad + col * k as f32;
        let (v0, v1) = (60.0, 60.0 + view_h);
        blit(
            &mut img,
            &atlas,
            pos2(x0, 20.0),
            &labels[k],
            [200, 196, 210],
            (0.0, ih as f32),
        );

        for x in (x0 - 10.0) as u32..(x0 + width + 10.0) as u32 {
            for y in [v0 as u32 - 1, v1 as u32] {
                img.put_pixel(x, y, image::Rgba([90, 84, 104, 255]));
            }
        }
        for (w, g) in words.iter().zip(&galleys) {
            let row = (w.pos.y / lh).floor();
            let rgb = if row < sung_row {
                [242, 240, 245]
            } else if row == sung_row {
                [196, 160, 255]
            } else {
                [110, 106, 120]
            };
            blit(
                &mut img,
                &atlas,
                pos2(x0 + w.pos.x, v0 + w.pos.y - top),
                g,
                rgb,
                (v0, v1),
            );
        }
    }
    let out = std::env::var("YTM_SHOT").unwrap_or_else(|_| "paging-before-after.png".into());
    img.save(&out).unwrap();
    println!("wrote {out}");
}

#[test]
#[ignore]
fn rtl_before_after_png() {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx, "Inter", &[]);
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
    }
    let titles = [
        "عمرو دياب - تملي معاك",
        "עומר אדם - תגידו לה",
        "Fairuz - نسم علينا الهوى (Live)",
    ];
    let lyric = "يا ليل الصب متى غده أقيام الساعة موعده رقد السمار فأرقه أسف للبين يردده";
    let (col, width) = (560.0, 470.0);
    let title_font = crate::theme::semibold(26.0);
    let lyric_font =
        crate::theme::lyric_font_for("Inter", crate::preset::Weight::Bold, 30.0, lyric);

    let mut draw: Vec<(Pos2, Arc<Galley>)> = Vec::new();
    ctx.fonts_mut(|f| {
        for (i, label) in ["Before (0.2.28)", "After"].into_iter().enumerate() {
            draw.push((
                pos2(30.0 + col * i as f32, 20.0),
                f.layout_no_wrap(label.into(), crate::theme::bold(20.0), Color32::WHITE),
            ));
        }
        for (k, t) in titles.iter().enumerate() {
            let y = 70.0 + k as f32 * 50.0;
            draw.push((
                pos2(30.0, y),
                f.layout_no_wrap(t.to_string(), title_font.clone(), Color32::WHITE),
            ));
            draw.push((
                pos2(30.0 + col, y),
                f.layout_job(crate::bidi::job(t, title_font.clone(), Color32::WHITE)),
            ));
        }

        let y = 240.0;
        let (lh, space) = (30.0 * 1.333, text_size(f, " ", &lyric_font).x);
        let mut at = vec2(0.0, 0.0);
        for word in lyric.split(' ') {
            let g = f.layout_no_wrap(word.into(), lyric_font.clone(), Color32::WHITE);
            if at.x > 0.0 && at.x + g.size().x > width {
                at = vec2(0.0, at.y + lh);
            }
            let w = g.size().x;
            draw.push((pos2(30.0, y) + at, g));
            at.x += w + space;
        }
        let toks = line_synced_parts(&Line {
            start: 0,
            dur: 1000,
            text: lyric.into(),
            ..Default::default()
        })
        .iter()
        .flat_map(split_part)
        .collect();
        let fl = flow(
            f,
            toks,
            &lyric_font,
            width,
            30.0 * 1.333,
            Align::Right,
            true,
            0.0,
            0.0,
        );
        for w in fl.words {
            draw.push((
                pos2(30.0 + col, y) + w.pos.to_vec2(),
                f.layout_no_wrap(w.text.clone(), lyric_font.clone(), Color32::WHITE),
            ));
        }
    });
    let atlas = ctx.fonts(|f| f.image());
    let (w, h) = ((col * 2.0) as u32, 470u32);
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([24, 22, 30, 255]));

    for y in 0..h {
        img.put_pixel(col as u32 - 15, y, image::Rgba([70, 66, 80, 255]));
    }
    for (at, g) in &draw {
        blit(&mut img, &atlas, *at, g, [242, 240, 245], (0.0, h as f32));
    }
    let out = std::env::var("YTM_SHOT").unwrap_or_else(|_| "rtl-before-after.png".into());
    img.save(&out).unwrap();
    println!("wrote {out}");
}

#[test]
fn line_synced_words_are_staggered() {
    let l = Line {
        start: 2000,
        dur: 3000,
        text: "one two  three".into(),
        ..Default::default()
    };
    let p = line_synced_parts(&l);
    let words: Vec<_> = p.iter().filter(|p| !p.text.trim().is_empty()).collect();
    assert_eq!(words[1].start, 2050);
    assert_eq!(words[2].start, 2100);
}

#[test]
fn letter_waves_crest_when_lit() {
    let w = letter_waves(4, 1.0, 0.9);
    assert!(w[0].0 < w[3].0);

    assert!(
        letter_waves(3, 0.0, 0.9)
            .iter()
            .all(|w| w.0 == 0.0 && (w.1 - 0.9).abs() < 1e-9)
    );
}

#[test]
fn a_soft_blur_isnt_redrawn_for_a_small_change_of_size() {
    assert_eq!(line_step(26.0, 1.004), line_step(26.0, 1.012));
    assert_ne!(line_step(26.0, 0.94), line_step(26.0, 1.012));
    assert_eq!(line_step(2.0, 1.001), line_step(2.0, 1.004));
    assert_ne!(line_step(2.0, 1.0), line_step(2.0, 1.012));

    assert_ne!(line_step(0.5, 1.001), line_step(0.5, 1.002));
}

#[test]
fn a_scroll_curve_grows_with_distance() {
    let curve = [620.0, 16.0, 650.0, 58.0, 12.0];

    assert!((curve_duration(0, 10.0, curve) - 0.650).abs() < 1e-6);
    assert!((curve_duration(-3, 10.0, curve) - (0.620 + 4f64.ln() * 0.016)).abs() < 1e-6);
    assert!((curve_duration(3, 10.0, curve) - (0.650 + 4f64.ln() * 0.058 + 0.036)).abs() < 1e-6);
}

#[test]
fn scroll_durations_follow_the_extension() {
    assert!((scroll_duration(0, 10.0) - (0.750 + 2f64.ln() * 0.08 + 0.02)).abs() < 1e-9);
    assert!((scroll_duration(-3, 10.0) - 0.810).abs() < 1e-9);
    assert!((scroll_duration(2, 10.0) - (0.750 + 4f64.ln() * 0.08 + 0.06)).abs() < 1e-9);
}

#[test]
fn gradient_is_soft_and_never_a_box() {
    let look = WordLook {
        opacity: 1.0,
        start: 0.5,
        end: 0.6,
        glow: 0.0,
        glow_alpha: 0.5,
    };
    let word = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0));
    let (f, cuts) = lit_gradient(&word, 0, 1, word, &look, false, false);
    assert_eq!(f(10.0), 1.0);
    assert!(f(55.0) > 0.0 && f(55.0) < 1.0);
    assert_eq!(f(70.0), 0.0);
    assert_eq!(cuts.len(), 2);
}

#[test]
fn note_path_is_closed() {
    let p = note_polygon();
    assert!(p.len() > 20);
    assert!(point_in_polygon(p, pos2(10.0, 17.0)));
    assert!(!point_in_polygon(p, pos2(2.0, 2.0)));
}
