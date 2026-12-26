//! Reading the fixed-length text fields of a tune's header.

/// The text up to the first zero, as Windows-1252, without trailing spaces.
pub(crate) fn text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| windows_1252(b))
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn windows_1252(byte: u8) -> char {
    const C1: [char; 32] = [
        '€', '\u{0081}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{008d}', 'Ž',
        '\u{008f}', '\u{0090}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{009d}', 'ž', 'Ÿ',
    ];
    if (0x80..=0x9f).contains(&byte) {
        C1[usize::from(byte - 0x80)]
    } else {
        char::from(byte)
    }
}
