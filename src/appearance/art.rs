use egui::Color32;

pub const SIZE: u32 = 64;

const TINT: f32 = 0.45;

const TINT_LUMA: f32 = 110.0;

const VIVID_SCORE: f32 = 0.05;

const VIVID_SHARE: f32 = 0.015;

const HUE_BINS: usize = 12;

const ACCENT_LUMA: f32 = 90.0;

const GREYSCALE: f32 = 0.05;

#[derive(Clone)]
pub struct Art {
    pub rgba: Vec<u8>,
    pub accent: Color32,
    pub brightness: f32,
}

pub fn process(bytes: &[u8]) -> anyhow::Result<Art> {
    let img = image::load_from_memory(bytes)?.to_rgb8();
    Ok(process_rgb(&img))
}

fn process_rgb(img: &image::RgbImage) -> Art {
    let (w, h) = img.dimensions();
    let (x, y, cw, ch) =
        crate::model::square_crop_px(w, h).map_or((0, 0, w, h), |(x, y, side)| (x, y, side, side));
    let view = image::imageops::crop_imm(img, x, y, cw, ch);
    process_small(&image::imageops::resize(
        &*view,
        SIZE,
        SIZE,
        image::imageops::FilterType::Triangle,
    ))
}

fn process_small(small: &image::RgbImage) -> Art {
    let look = analyse(small);
    let px: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    backdrop(px, &look)
}

fn backdrop(mut px: Vec<[f32; 3]>, look: &Look) -> Art {
    let brightness = px
        .iter()
        .map(|p| (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]) / 255.0)
        .sum::<f32>()
        / px.len().max(1) as f32;

    let mut tint = [
        look.accent.r() as f32,
        look.accent.g() as f32,
        look.accent.b() as f32,
    ];
    let tint_luma = 0.299 * tint[0] + 0.587 * tint[1] + 0.114 * tint[2];
    if tint_luma > TINT_LUMA {
        let k = TINT_LUMA / tint_luma;
        for c in &mut tint {
            *c *= k;
        }
    }
    for p in &mut px {
        let luma = (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]) / 255.0;
        let dark = 1.0 - smoothstep(0.0, 0.5, luma);
        let pull = dark * TINT * look.colour;
        for c in 0..3 {
            p[c] += (tint[c] - p[c]) * pull;
        }
    }

    for _ in 0..3 {
        px = box_blur(&px, SIZE as usize, 6);
    }
    let rgba = px
        .iter()
        .flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255])
        .collect();
    Art {
        rgba,
        accent: readable(look.accent),
        brightness,
    }
}

pub fn soften(art: &mut Art, passes: u32) {
    if passes == 0 {
        return;
    }
    let n = SIZE as usize;
    let mut px: Vec<[f32; 3]> = art
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    for _ in 0..passes.min(6) {
        px = box_blur(&px, n, 3);
    }
    art.rgba = px
        .iter()
        .flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255])
        .collect();
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn box_blur(src: &[[f32; 3]], n: usize, r: usize) -> Vec<[f32; 3]> {
    let pass = |src: &[[f32; 3]], horizontal: bool| -> Vec<[f32; 3]> {
        let mut out = vec![[0.0; 3]; src.len()];
        for y in 0..n {
            for x in 0..n {
                let mut acc = [0.0; 3];
                for k in 0..=2 * r {
                    let o = k as isize - r as isize;
                    let (sx, sy) = if horizontal {
                        ((x as isize + o).clamp(0, n as isize - 1) as usize, y)
                    } else {
                        (x, (y as isize + o).clamp(0, n as isize - 1) as usize)
                    };
                    let p = src[sy * n + sx];
                    for c in 0..3 {
                        acc[c] += p[c];
                    }
                }
                let d = (2 * r + 1) as f32;
                out[y * n + x] = [acc[0] / d, acc[1] / d, acc[2] / d];
            }
        }
        out
    };
    pass(&pass(src, true), false)
}

struct Look {
    accent: Color32,
    colour: f32,
}

fn analyse(img: &image::RgbImage) -> Look {
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);

    let (mut chroma, mut bins, mut bucket_n) = (0.0f32, [[0.0f32; 5]; HUE_BINS], 0.0f32);
    for p in img.pixels() {
        let rgb = [
            p[0] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[2] as f32 / 255.0,
        ];
        for c in 0..3 {
            sum[c] += rgb[c];
        }
        n += 1.0;
        let (max, min) = (
            rgb[0].max(rgb[1]).max(rgb[2]),
            rgb[0].min(rgb[1]).min(rgb[2]),
        );
        chroma += max - min;

        if max <= 0.45 {
            continue;
        }
        let sat = (max - min) / max;
        let score = sat * sat * (1.0 - (max - 0.75).abs()) * smoothstep(0.45, 0.6, max);
        if score > VIVID_SCORE {
            let bin = &mut bins[hue_bin(rgb, max, min)];
            for c in 0..3 {
                bin[c] += rgb[c] * score;
            }
            bin[3] += score;
            bin[4] += 1.0;
            bucket_n += 1.0;
        }
    }
    let mean = [sum[0] / n, sum[1] / n, sum[2] / n];

    let raw = (chroma / n + bucket_n / n * 0.35).clamp(0.0, 1.0);
    let colour = smoothstep(GREYSCALE, 0.26, raw);

    let luma = 0.299 * mean[0] + 0.587 * mean[1] + 0.114 * mean[2];
    let neutral = if luma > 0.6 { 140.0 } else { 210.0 };

    let group = |i: usize| {
        let mut g = [0.0f32; 5];
        for d in [HUE_BINS - 1, 0, 1] {
            let bin = bins[(i + d) % HUE_BINS];
            for c in 0..5 {
                g[c] += bin[c];
            }
        }
        g
    };
    let centred = |&i: &usize| bins[i][3] * 4.0 >= group(i)[3];
    let vivid = (0..HUE_BINS)
        .filter(centred)
        .map(group)
        .filter(|g| g[4] / n >= VIVID_SHARE)
        .max_by(|a, b| a[3].total_cmp(&b[3]));
    let accent = if let Some(v) = vivid {
        lift(
            [
                v[0] / v[3] * 255.0,
                v[1] / v[3] * 255.0,
                v[2] / v[3] * 255.0,
            ],
            3.5,
        )
    } else if colour <= 0.0 {
        Color32::from_gray(neutral as u8)
    } else {
        let mut c = lift([mean[0] * 255.0, mean[1] * 255.0, mean[2] * 255.0], 3.0);

        let keep = (colour * 2.0).min(1.0);
        if keep < 1.0 {
            let fade = |v: u8| (neutral + (f32::from(v) - neutral) * keep) as u8;
            c = Color32::from_rgb(fade(c.r()), fade(c.g()), fade(c.b()));
        }
        c
    };
    Look { accent, colour }
}

fn hue_bin(rgb: [f32; 3], max: f32, min: f32) -> usize {
    let d = max - min;
    let h = if max == rgb[0] {
        ((rgb[1] - rgb[2]) / d).rem_euclid(6.0)
    } else if max == rgb[1] {
        (rgb[2] - rgb[0]) / d + 2.0
    } else {
        (rgb[0] - rgb[1]) / d + 4.0
    };
    ((h / 6.0 * HUE_BINS as f32) as usize).min(HUE_BINS - 1)
}

fn lift(c: [f32; 3], gain_cap: f32) -> Color32 {
    let max = c[0].max(c[1]).max(c[2]).max(1.0);
    let k = (220.0 / max).clamp(1.0, gain_cap);
    Color32::from_rgb(
        (c[0] * k).min(255.0) as u8,
        (c[1] * k).min(255.0) as u8,
        (c[2] * k).min(255.0) as u8,
    )
}

fn readable(c: Color32) -> Color32 {
    let c = [c.r(), c.g(), c.b()].map(f32::from);
    let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let t = ((ACCENT_LUMA - l) / (255.0 - l)).clamp(0.0, 1.0);
    let c = c.map(|v| (v + (255.0 - v) * t) as u8);
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn idle() -> Art {
    let n = SIZE as usize;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);

            let glow = ((1.0 - fy) * fx).powf(0.8);
            let ember = fy * (1.0 - fx) * 0.35;
            let r = 14.0 + 170.0 * glow + 70.0 * ember;
            let g = 6.0 + 8.0 * glow + 4.0 * ember;
            let b = 9.0 + 20.0 * glow + 10.0 * ember;
            rgba.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
    Art {
        rgba,
        accent: crate::theme::RED,
        brightness: 0.0,
    }
}

const READABLE_KNEE: f32 = 0.2;

const READABLE_CAP: f32 = 0.3;

pub fn readable_dim(shown: f32) -> f32 {
    if !shown.is_finite() || shown <= READABLE_KNEE {
        return 1.0;
    }
    let room = READABLE_CAP - READABLE_KNEE;
    let eased = READABLE_KNEE + room * (1.0 - (-(shown - READABLE_KNEE) / room).exp());
    eased / shown
}

#[cfg(test)]
pub fn playlist_cover(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    use image::ImageDecoder;
    const COVER_PX: u32 = 1200;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;

    image::Limits::default().reserve(decoder.total_bytes())?;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let img = match img.color().has_alpha() {
        true => {
            let rgba = img.to_rgba8();
            image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
                let [r, g, b, a] = rgba.get_pixel(x, y).0;
                let on_black = |c: u8| (c as u16 * a as u16 / 255) as u8;
                image::Rgb([on_black(r), on_black(g), on_black(b)])
            })
        }
        false => img.to_rgb8(),
    };
    let side = img.width().min(img.height());
    anyhow::ensure!(side > 0, "the picture is empty");
    let square = image::imageops::crop_imm(
        &img,
        (img.width() - side) / 2,
        (img.height() - side) / 2,
        side,
        side,
    )
    .to_image();
    let square = if side > COVER_PX {
        image::imageops::resize(
            &square,
            COVER_PX,
            COVER_PX,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        square
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&square)?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests;
