pub(crate) fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

pub(crate) fn boxes(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let size = be32(bytes, at)? as usize;
        let body = bytes.get(at + 8..at + size).filter(|_| size >= 8)?;
        let kind = &bytes[at + 4..at + 8];
        at += size;
        Some((kind, body))
    })
}

pub(crate) fn find<'a>(bytes: &'a [u8], path: &[&str]) -> Option<&'a [u8]> {
    let (head, rest) = path.split_first()?;
    let body = boxes(bytes).find(|(kind, _)| *kind == head.as_bytes())?.1;
    if rest.is_empty() {
        Some(body)
    } else {
        find(body, rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_nested_boxes_without_reading_past_input() {
        let bytes = [0, 0, 0, 12, b'm', b'o', b'o', b'v', 0, 0, 0, 4];
        assert_eq!(find(&bytes, &["moov"]), Some(&[0, 0, 0, 4][..]));
        assert_eq!(find(&bytes, &["moov", "trak"]), None);
        assert_eq!(boxes(&bytes).count(), 1);
    }
}
