use std::borrow::Cow;

use unicode_bidi::{Level, ParagraphBidiInfo};

pub fn rtl_letter(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

pub fn has_rtl(text: &str) -> bool {
    text.chars().any(rtl_letter)
}

pub fn rtl_base(text: &str) -> bool {
    has_rtl(text) && ParagraphBidiInfo::new(text, None).paragraph_level.is_rtl()
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        c => c,
    }
}

pub fn visual(text: &str) -> Cow<'_, str> {
    if !has_rtl(text) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.split('\n')
            .map(|l| visual_pieces(l, rtl_base(l)).concat())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

pub fn job(text: &str, font: egui::FontId, color: egui::Color32) -> egui::text::LayoutJob {
    job_based(text, font, color, None)
}

pub fn job_based(
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    base: Option<bool>,
) -> egui::text::LayoutJob {
    use egui::epaint::text::{ByteIndex, LayoutSection};
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat::simple(font, color);

    let push = |job: &mut egui::text::LayoutJob, s: &str| {
        let start = job.text.len();
        job.text.push_str(s);
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            byte_range: ByteIndex(start)..ByteIndex(job.text.len()),
            format: format.clone(),
        });
    };
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            push(&mut job, "\n");
        }
        for piece in visual_pieces(line, base.unwrap_or_else(|| rtl_base(line))) {
            push(&mut job, &piece);
        }
    }
    job
}

fn visual_pieces(line: &str, rtl: bool) -> Vec<String> {
    if !has_rtl(line) {
        return vec![line.to_owned()];
    }
    let info = ParagraphBidiInfo::new(line, Some(if rtl { Level::rtl() } else { Level::ltr() }));
    let (levels, runs) = info.visual_runs(0..line.len());
    let mut out = Vec::new();
    for run in runs {
        let text = &line[run.clone()];
        if !levels[run.start].is_rtl() {
            out.push(text.to_owned());
            continue;
        }

        let mut pieces: Vec<Cow<str>> = Vec::new();
        let mut start: Option<usize> = None;
        for (i, c) in text.char_indices() {
            if rtl_letter(c) {
                start.get_or_insert(i);
                continue;
            }
            if let Some(s) = start.take() {
                pieces.push(Cow::Borrowed(&text[s..i]));
            }
            pieces.push(Cow::Owned(mirror(c).to_string()));
        }
        if let Some(s) = start {
            pieces.push(Cow::Borrowed(&text[s..]));
        }
        out.extend(pieces.into_iter().rev().map(Cow::into_owned));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ltr_text_is_untouched() {
        assert!(matches!(visual("Hello (world)"), Cow::Borrowed(_)));
    }

    #[test]
    fn rtl_words_go_right_to_left() {
        assert_eq!(visual("שלום עולם"), "עולם שלום");
        assert_eq!(visual("مرحبا بالعالم"), "بالعالم مرحبا");

        assert_eq!(visual("שלום עולם."), ".עולם שלום");
    }

    #[test]
    fn numbers_and_latin_stay_left_to_right() {
        assert_eq!(visual("שיר 123"), "123 שיר");
        assert_eq!(visual("אני אוהב Taylor Swift"), "Taylor Swift אוהב אני");

        assert_eq!(visual("Song (שלום עולם) remix"), "Song (עולם שלום) remix");
    }

    #[test]
    fn brackets_mirror_in_rtl() {
        assert_eq!(visual("(שלום)"), "(שלום)");
        assert!(rtl_base("שלום world"));
        assert!(!rtl_base("hello שלום"));
    }

    fn display(text: &str, rtl: bool) -> String {
        job_based(
            text,
            egui::FontId::default(),
            egui::Color32::WHITE,
            Some(rtl),
        )
        .text
    }

    #[test]
    fn a_right_to_left_sentence_starting_in_latin_can_still_read_right_to_left() {
        let line = "256 kbps بدلاً من 128.";

        let ltr = display(line, false);
        assert!(ltr.starts_with("256 kbps") && ltr.ends_with('.'), "{ltr}");

        let rtl = display(line, true);
        assert!(rtl.starts_with('.') && rtl.ends_with("kbps 256"), "{rtl}");
        assert_eq!(display("الصق الرمز في Music", true), "Music في الرمز الصق");
    }
}
