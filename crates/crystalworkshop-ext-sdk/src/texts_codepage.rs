//! Whether a menu string fits the ZTR codepage of a locale.
//!
//! `ch` / `c` is Big5, `ck` is GBK, `kr` / `k` is CP949, and every other
//! locale is Shift-JIS. ASCII uses the one-byte shape only. Anything else is
//! accepted when the codec's bytes decode back to that scalar, and otherwise
//! when the scalar is on that page's Latin row.

use encoding_rs::{BIG5, EUC_KR, Encoding, GBK, SHIFT_JIS};

/// `(lead, trail, char)` for the CP932 Latin row. Lead is `0x85`.
const LATIN_0X85: &[(u8, u8, char)] = &[
    (0x85, 0x40, '€'),
    (0x85, 0x42, '‚'),
    (0x85, 0x44, '„'),
    (0x85, 0x45, '…'),
    (0x85, 0x46, '†'),
    (0x85, 0x47, '‡'),
    (0x85, 0x49, '‰'),
    (0x85, 0x4A, 'Š'),
    (0x85, 0x4B, '‹'),
    (0x85, 0x4C, 'Œ'),
    (0x85, 0x4E, 'Ž'),
    (0x85, 0x51, '‘'),
    (0x85, 0x52, '’'),
    (0x85, 0x53, '“'),
    (0x85, 0x54, '”'),
    (0x85, 0x55, '•'),
    (0x85, 0x56, '-'),
    (0x85, 0x57, '—'),
    (0x85, 0x59, '™'),
    (0x85, 0x5A, 'š'),
    (0x85, 0x5B, '›'),
    (0x85, 0x5C, 'œ'),
    (0x85, 0x5E, 'ž'),
    (0x85, 0x5F, 'Ÿ'),
    (0x85, 0x61, '¡'),
    (0x85, 0x62, '¢'),
    (0x85, 0x63, '£'),
    (0x85, 0x64, '¤'),
    (0x85, 0x65, '¥'),
    (0x85, 0x66, '¦'),
    (0x85, 0x67, '§'),
    (0x85, 0x68, '¨'),
    (0x85, 0x69, '©'),
    (0x85, 0x6A, 'ª'),
    (0x85, 0x6B, '«'),
    (0x85, 0x6C, '¬'),
    (0x85, 0x6E, '®'),
    (0x85, 0x6F, '¯'),
    (0x85, 0x70, '°'),
    (0x85, 0x71, '±'),
    (0x85, 0x72, '²'),
    (0x85, 0x73, '³'),
    (0x85, 0x74, '´'),
    (0x85, 0x75, 'µ'),
    (0x85, 0x76, '¶'),
    (0x85, 0x77, '·'),
    (0x85, 0x78, '¸'),
    (0x85, 0x79, '¹'),
    (0x85, 0x7A, 'º'),
    (0x85, 0x7B, '»'),
    (0x85, 0x7C, '¼'),
    (0x85, 0x7D, '½'),
    (0x85, 0x7E, '¾'),
    (0x85, 0x7F, '¿'),
    (0x85, 0x9F, 'À'),
    (0x85, 0x81, 'Á'),
    (0x85, 0x82, 'Â'),
    (0x85, 0x83, 'Ã'),
    (0x85, 0x84, 'Ä'),
    (0x85, 0x85, 'Å'),
    (0x85, 0x86, 'Æ'),
    (0x85, 0x87, 'Ç'),
    (0x85, 0x88, 'È'),
    (0x85, 0x89, 'É'),
    (0x85, 0x8A, 'Ê'),
    (0x85, 0x8B, 'Ë'),
    (0x85, 0x8C, 'Ì'),
    (0x85, 0x8D, 'Í'),
    (0x85, 0x8E, 'Î'),
    (0x85, 0x8F, 'Ï'),
    (0x85, 0x90, 'Ð'),
    (0x85, 0x91, 'Ñ'),
    (0x85, 0x92, 'Ò'),
    (0x85, 0x93, 'Ó'),
    (0x85, 0x94, 'Ô'),
    (0x85, 0x95, 'Õ'),
    (0x85, 0x96, 'Ö'),
    (0x85, 0xB6, '×'),
    (0x85, 0x98, 'Ø'),
    (0x85, 0x99, 'Ù'),
    (0x85, 0x9A, 'Ú'),
    (0x85, 0x9B, 'Û'),
    (0x85, 0x9C, 'Ü'),
    (0x85, 0x9D, 'Ý'),
    (0x85, 0xBD, 'Þ'),
    (0x85, 0xBE, 'ß'),
    (0x85, 0xBF, 'à'),
    (0x85, 0xC0, 'á'),
    (0x85, 0xC1, 'â'),
    (0x85, 0xC2, 'ã'),
    (0x85, 0xC3, 'ä'),
    (0x85, 0xC4, 'å'),
    (0x85, 0xC5, 'æ'),
    (0x85, 0xC6, 'ç'),
    (0x85, 0xC7, 'è'),
    (0x85, 0xC8, 'é'),
    (0x85, 0xC9, 'ê'),
    (0x85, 0xCA, 'ë'),
    (0x85, 0xCB, 'ì'),
    (0x85, 0xCC, 'í'),
    (0x85, 0xCD, 'î'),
    (0x85, 0xCE, 'ï'),
    (0x85, 0xCF, 'ð'),
    (0x85, 0xD0, 'ñ'),
    (0x85, 0xD1, 'ò'),
    (0x85, 0xD2, 'ó'),
    (0x85, 0xD3, 'ô'),
    (0x85, 0xD4, 'õ'),
    (0x85, 0xD5, 'ö'),
    (0x85, 0xD6, '÷'),
    (0x85, 0xD7, 'ø'),
    (0x85, 0xD8, 'ù'),
    (0x85, 0xD9, 'ú'),
    (0x85, 0xDA, 'û'),
    (0x85, 0xDB, 'ü'),
    (0x85, 0xDC, 'ý'),
    (0x85, 0xDD, 'þ'),
    (0x85, 0xDE, 'ÿ'),
];

/// `(lead, trail, char)` for the Big5, CP949, and GBK Latin row. Lead is `0x80`.
const LATIN_0X80: &[(u8, u8, char)] = &[
    (0x80, 0x40, '€'),
    (0x80, 0x42, '‚'),
    (0x80, 0x44, '„'),
    (0x80, 0x45, '…'),
    (0x80, 0x46, '†'),
    (0x80, 0x47, '‡'),
    (0x80, 0x49, '‰'),
    (0x80, 0x4A, 'Š'),
    (0x80, 0x4B, '‹'),
    (0x80, 0x4C, 'Œ'),
    (0x80, 0x4E, 'Ž'),
    (0x80, 0x51, '‘'),
    (0x80, 0x52, '’'),
    (0x80, 0x53, '“'),
    (0x80, 0x54, '”'),
    (0x80, 0x55, '•'),
    (0x80, 0x56, '-'),
    (0x80, 0x57, '—'),
    (0x80, 0x59, '™'),
    (0x80, 0x5A, 'š'),
    (0x80, 0x5B, '›'),
    (0x80, 0x5C, 'œ'),
    (0x80, 0x5E, 'ž'),
    (0x80, 0x5F, 'Ÿ'),
    (0x80, 0x61, '¡'),
    (0x80, 0x62, '¢'),
    (0x80, 0x63, '£'),
    (0x80, 0x64, '¤'),
    (0x80, 0x65, '¥'),
    (0x80, 0x66, '¦'),
    (0x80, 0x67, '§'),
    (0x80, 0x68, '¨'),
    (0x80, 0x69, '©'),
    (0x80, 0x6A, 'ª'),
    (0x80, 0x6B, '«'),
    (0x80, 0x6C, '¬'),
    (0x80, 0x6E, '®'),
    (0x80, 0x6F, '¯'),
    (0x80, 0x70, '°'),
    (0x80, 0x71, '±'),
    (0x80, 0x72, '²'),
    (0x80, 0x73, '³'),
    (0x80, 0x74, '´'),
    (0x80, 0x75, 'µ'),
    (0x80, 0x76, '¶'),
    (0x80, 0x77, '·'),
    (0x80, 0x78, '¸'),
    (0x80, 0x79, '¹'),
    (0x80, 0x7A, 'º'),
    (0x80, 0x7B, '»'),
    (0x80, 0x7C, '¼'),
    (0x80, 0x7D, '½'),
    (0x80, 0x7E, '¾'),
    (0x80, 0x7F, '¿'),
    (0x80, 0x9F, 'À'),
    (0x80, 0x81, 'Á'),
    (0x80, 0x82, 'Â'),
    (0x80, 0x83, 'Ã'),
    (0x80, 0x84, 'Ä'),
    (0x80, 0x85, 'Å'),
    (0x80, 0x86, 'Æ'),
    (0x80, 0x87, 'Ç'),
    (0x80, 0x88, 'È'),
    (0x80, 0x89, 'É'),
    (0x80, 0x8A, 'Ê'),
    (0x80, 0x8B, 'Ë'),
    (0x80, 0x8C, 'Ì'),
    (0x80, 0x8D, 'Í'),
    (0x80, 0x8E, 'Î'),
    (0x80, 0x8F, 'Ï'),
    (0x80, 0x90, 'Ð'),
    (0x80, 0x91, 'Ñ'),
    (0x80, 0x92, 'Ò'),
    (0x80, 0x93, 'Ó'),
    (0x80, 0x94, 'Ô'),
    (0x80, 0x95, 'Õ'),
    (0x80, 0x96, 'Ö'),
    (0x80, 0xB6, '×'),
    (0x80, 0x98, 'Ø'),
    (0x80, 0x99, 'Ù'),
    (0x80, 0x9A, 'Ú'),
    (0x80, 0x9B, 'Û'),
    (0x80, 0x9C, 'Ü'),
    (0x80, 0x9D, 'Ý'),
    (0x80, 0xBD, 'Þ'),
    (0x80, 0xBE, 'ß'),
    (0x80, 0xBF, 'à'),
    (0x80, 0xC0, 'á'),
    (0x80, 0xC1, 'â'),
    (0x80, 0xC2, 'ã'),
    (0x80, 0xC3, 'ä'),
    (0x80, 0xC4, 'å'),
    (0x80, 0xC5, 'æ'),
    (0x80, 0xC6, 'ç'),
    (0x80, 0xC7, 'è'),
    (0x80, 0xC8, 'é'),
    (0x80, 0xC9, 'ê'),
    (0x80, 0xCA, 'ë'),
    (0x80, 0xCB, 'ì'),
    (0x80, 0xCC, 'í'),
    (0x80, 0xCD, 'î'),
    (0x80, 0xCE, 'ï'),
    (0x80, 0xCF, 'ð'),
    (0x80, 0xD0, 'ñ'),
    (0x80, 0xD1, 'ò'),
    (0x80, 0xD2, 'ó'),
    (0x80, 0xD3, 'ô'),
    (0x80, 0xD4, 'õ'),
    (0x80, 0xD5, 'ö'),
    (0x80, 0xD6, '÷'),
    (0x80, 0xD7, 'ø'),
    (0x80, 0xD8, 'ù'),
    (0x80, 0xD9, 'ú'),
    (0x80, 0xDA, 'û'),
    (0x80, 0xDB, 'ü'),
    (0x80, 0xDC, 'ý'),
    (0x80, 0xDD, 'þ'),
    (0x80, 0xDE, 'ÿ'),
];

/// Text codepage of a ZTR locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Codepage {
    /// Shift-JIS / Windows-932: English, European, Russian, Japanese.
    Cp932,
    /// Big5 / Windows-950: Traditional Chinese (`ch`, `c`).
    Cp950,
    /// CP949 / Unified Hangul Code (EUC-KR superset): Korean (`kr`, `k`).
    Korean,
    /// GBK / Windows-936: Simplified Chinese (`ck`).
    Gbk,
}

impl Codepage {
    /// Codepage for a locale suffix (`us`, `jp`, `ch`, `kr`, ...).
    fn for_locale(locale: &str) -> Codepage {
        match locale.to_ascii_lowercase().as_str() {
            "ch" | "c" => Codepage::Cp950,
            "ck" => Codepage::Gbk,
            "kr" | "k" => Codepage::Korean,
            _ => Codepage::Cp932,
        }
    }

    // `encoding_rs::EUC_KR` is the WHATWG `euc-kr` (windows-949 / UHC).
    // `encoding_rs::GBK` is windows-936.
    fn encoding(self) -> &'static Encoding {
        match self {
            Codepage::Cp932 => SHIFT_JIS,
            Codepage::Cp950 => BIG5,
            Codepage::Korean => EUC_KR,
            Codepage::Gbk => GBK,
        }
    }

    /// Control-code lead bytes of this locale group (color, icons, buttons,
    /// placeholders). A pair starting with one of them is always a tag, never
    /// text, even where the codepage has a glyph there (Korean `AA` / `AB` /
    /// `AC` are KS X 1001 kana / Cyrillic rows).
    const fn tag_leads(self) -> &'static [u8] {
        match self {
            // icons F0/F2, buttons F1, placeholders F4-F8, color F9.
            Codepage::Cp932 => &[0xF0, 0xF1, 0xF2, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9],
            // icons + buttons FA/FB, entity FC, counter FD, color FE.
            Codepage::Cp950 => &[0xFA, 0xFB, 0xFC, 0xFD, 0xFE],
            // entity AA, counter AB, color AC, icons + buttons C9, icons FE.
            Codepage::Korean => &[0xAA, 0xAB, 0xAC, 0xC9, 0xFE],
            // icons + buttons AA, icons AB, entity AC, counter AD, color AE.
            Codepage::Gbk => &[0xAA, 0xAB, 0xAC, 0xAD, 0xAE],
        }
    }

    /// Whether `byte` is one of [`Self::tag_leads`].
    fn is_tag_lead(self, byte: u8) -> bool {
        self.tag_leads().contains(&byte)
    }

    fn base_chara_keys(self) -> &'static [(u8, u8, char)] {
        match self {
            Codepage::Cp932 => LATIN_0X85,
            Codepage::Cp950 | Codepage::Korean | Codepage::Gbk => LATIN_0X80,
        }
    }

    /// Whether `bytes` is a well-formed multibyte character shape for this
    /// codepage (control-code lead ranges are excluded).
    fn multibyte_shape(self, lead: u8, trail: u8) -> bool {
        if self.is_tag_lead(lead) {
            return false;
        }
        match self {
            // JIS X 0208 + NEC/IBM rows; 0xF0..=0xF9 (EUDC) carry control codes.
            Codepage::Cp932 => {
                matches!(lead, 0x81..=0x9F | 0xE0..=0xEF | 0xFA..=0xFC)
                    && matches!(trail, 0x40..=0x7E | 0x80..=0xFC)
            }
            // Big5 proper (+ETEN); 0xFA.. carries control codes.
            Codepage::Cp950 => {
                matches!(lead, 0xA1..=0xF9) && matches!(trail, 0x40..=0x7E | 0xA1..=0xFE)
            }
            // CP949: KS X 1001 (A1..FE x A1..FE) plus the UHC hangul extension
            // (81..FE x 41..5A | 61..7A | 81..FE); tag leads excluded above.
            Codepage::Korean => {
                matches!(lead, 0x81..=0xFE)
                    && matches!(trail, 0x41..=0x5A | 0x61..=0x7A | 0x81..=0xFE)
            }
            // GBK: 81..FE x 40..7E | 80..FE; tag leads excluded above.
            Codepage::Gbk => {
                matches!(lead, 0x81..=0xFE) && matches!(trail, 0x40..=0x7E | 0x80..=0xFE)
            }
        }
    }

    fn single_byte_shape(self, byte: u8) -> bool {
        match self {
            Codepage::Cp932 => matches!(byte, 0x09 | 0x20..=0x7E | 0xA1..=0xDF),
            // 0x09 (TAB) occurs as literal text in every retail locale.
            Codepage::Cp950 | Codepage::Korean | Codepage::Gbk => {
                matches!(byte, 0x09 | 0x20..=0x7E)
            }
        }
    }

    /// Decodes one character without the canonical check.
    fn raw_decode(self, bytes: &[u8]) -> Option<char> {
        match *bytes {
            [byte] if self.single_byte_shape(byte) => {
                if byte < 0x80 {
                    return Some(byte as char);
                }
                // A high single byte does not return here. CP932 halfwidth
                // `ｱ` (`0xB1`) falls through to `decode_without_bom_handling`.
            }
            [lead, trail] => {
                let game_char = self
                    .base_chara_keys()
                    .iter()
                    .find(|(b1, b2, _)| *b1 == lead && *b2 == trail)
                    .map(|entry| entry.2);
                if game_char.is_some() || !self.multibyte_shape(lead, trail) {
                    return game_char;
                }
            }
            _ => return None,
        }
        let (decoded, had_errors) = self.encoding().decode_without_bom_handling(bytes);
        let mut chars = decoded.chars();
        match (had_errors, chars.next(), chars.next()) {
            // GBK's user-defined rows decode to the Private Use Area: no glyph
            // in the game font, so they stay control codes.
            (false, Some(ch), None)
                if !(self == Codepage::Gbk && ('\u{E000}'..='\u{F8FF}').contains(&ch)) =>
            {
                Some(ch)
            }
            _ => None,
        }
    }

    /// Canonical bytes for `ch`, or `None` if the codepage cannot represent it.
    fn encode_char(self, ch: char) -> Option<Vec<u8>> {
        if ch.is_ascii() {
            return self.single_byte_shape(ch as u8).then(|| vec![ch as u8]);
        }
        let mut buf = [0u8; 4];
        let (encoded, _, had_errors) = self.encoding().encode(ch.encode_utf8(&mut buf));
        if !had_errors && !encoded.is_empty() && self.raw_decode(&encoded) == Some(ch) {
            return Some(encoded.into_owned());
        }
        self.base_chara_keys()
            .iter()
            .find(|entry| entry.2 == ch)
            .map(|&(b1, b2, _)| vec![b1, b2])
    }

    /// Encodes a whole string; `Err((char_index, char))` for the first
    /// unrepresentable character. `char_index` is a scalar index.
    fn encode_str(self, text: &str) -> Result<Vec<u8>, (usize, char)> {
        let mut out = Vec::with_capacity(text.len());
        for (index, ch) in text.chars().enumerate() {
            out.extend(self.encode_char(ch).ok_or((index, ch))?);
        }
        Ok(out)
    }
}

/// `Ok(())` when `text` can be stored as a ZTR menu string for `locale`.
/// `Err((char_index, ch))` is the first scalar `Codepage::for_locale(locale).encode_str` would reject.
pub fn check_codepage(locale: &str, text: &str) -> Result<(), (usize, char)> {
    Codepage::for_locale(locale).encode_str(text).map(|_| ())
}

/// `check_codepage(locale, text).is_ok()`.
pub fn is_encodable(locale: &str, text: &str) -> bool {
    check_codepage(locale, text).is_ok()
}

#[cfg(test)]
mod tests {
    use super::{check_codepage, is_encodable};

    #[test]
    fn spec_table() {
        assert_eq!(check_codepage("us", "ok"), Ok(()));
        assert_eq!(check_codepage("us", "\t"), Ok(()));
        assert_eq!(check_codepage("us", "\n"), Err((0, '\n')));
        assert_eq!(check_codepage("us", "ok한"), Err((2, '한')));
        assert_eq!(check_codepage("us", "😀"), Err((0, '😀')));
        assert!(check_codepage("jp", "テスト漢字").is_ok());
        assert!(check_codepage("jp", "é").is_ok());
        assert!(check_codepage("jp", "¥").is_ok());
        assert!(check_codepage("jp", "ｱ").is_ok());
        assert_eq!(check_codepage("us", "한"), Err((0, '한')));
        assert!(check_codepage("kr", "한국어똠").is_ok());
        assert_eq!(check_codepage("kr", "ｱ"), Err((0, 'ｱ')));
        assert_eq!(check_codepage("kr", "ぅ"), Err((0, 'ぅ')));
        assert!(check_codepage("k", "한").is_ok());
        assert!(check_codepage("ch", "中文").is_ok());
        assert!(check_codepage("c", "中文").is_ok());
        assert!(check_codepage("CH", "中文").is_ok());
        assert!(check_codepage("ck", "简体中文").is_ok());
        assert!(check_codepage("ck", "ñ").is_ok());
        assert!(check_codepage("ck", "é").is_ok());
        assert_eq!(check_codepage("ck", "狜"), Err((0, '狜')));
        assert!(is_encodable("us", "ok") && !is_encodable("us", "한"));
    }
}
