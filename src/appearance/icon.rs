const ICO: &[u8] = include_bytes!("../../assets/icon/icon.ico");

pub fn window_icon() -> Option<egui::IconData> {
    let u16_at = |i: usize| {
        ICO.get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let u32_at = |i: usize| {
        ICO.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let best = (0..u16_at(4)?)
        .filter_map(|i| {
            let e = 6 + 16 * i;
            let w = match *ICO.get(e)? {
                0 => 256,
                w => w as u32,
            };
            let (len, off) = (u32_at(e + 8)?, u32_at(e + 12)?);
            Some((w, ICO.get(off..off + len)?))
        })
        .max_by_key(|(w, _)| *w)?;
    let img = image::load_from_memory(best.1).ok()?.into_rgba8();
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}
