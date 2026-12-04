//! A unit DLL's export table and named sections, read from the PE32 file: a
//! unit must export exactly `init` and `shutdown` ([`is_unit`]); a derived
//! settings tree's manifest is the [`crate::manifest::SECTION`] section
//! ([`section`]). Used by the `export_check` and `manifest_dump` examples and
//! by tests; portable (no Windows API).

/// The two exports of every unit, in PE name-table order.
pub const UNIT_EXPORTS: [&str; 2] = ["init", "shutdown"];

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Export names of a PE32 (x86) image file, in name-table order; `None`
/// when the bytes are not a well-formed PE32 image.
pub fn exports(b: &[u8]) -> Option<Vec<String>> {
    let pe = u32_at(b, 0x3c)? as usize;
    if u32_at(b, pe)? != 0x4550 || u16_at(b, pe + 24)? != 0x10b {
        return None;
    }
    let sections = u16_at(b, pe + 6)? as usize;
    let optional = u16_at(b, pe + 20)? as usize;
    let export_rva = u32_at(b, pe + 24 + 96)? as usize;
    let table = pe + 24 + optional;
    let file_offset = |rva: usize| -> Option<usize> {
        (0..sections).find_map(|i| {
            let s = table + i * 40;
            let va = u32_at(b, s + 12)? as usize;
            let size = (u32_at(b, s + 8)? as usize).max(u32_at(b, s + 16)? as usize);
            (va..va + size)
                .contains(&rva)
                .then(|| Some(rva - va + u32_at(b, s + 20)? as usize))?
        })
    };
    if export_rva == 0 {
        return Some(Vec::new());
    }
    let dir = file_offset(export_rva)?;
    let count = u32_at(b, dir + 24)? as usize;
    let names = file_offset(u32_at(b, dir + 32)? as usize)?;
    (0..count)
        .map(|i| {
            let at = file_offset(u32_at(b, names + i * 4)? as usize)?;
            let end = at + b.get(at..)?.iter().position(|&c| c == 0)?;
            Some(String::from_utf8_lossy(&b[at..end]).into_owned())
        })
        .collect()
}

/// Whether `names` is exactly [`UNIT_EXPORTS`].
pub fn is_unit(names: &[String]) -> bool {
    names == UNIT_EXPORTS
}

/// Why [`section`] refused an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionError {
    /// Not a PE32 (x86) image.
    NotPe32,
    /// A header or the section's data lies outside the file.
    Truncated,
    /// Two sections have the name.
    Duplicate,
}

/// The data of the section named `name` (at most 8 bytes) of a PE32 image
/// file: its raw data cut to its virtual size (the linker pads raw data to
/// the file alignment). `Ok(None)` when no section has that name.
pub fn section<'a>(b: &'a [u8], name: &str) -> Result<Option<&'a [u8]>, SectionError> {
    if name.len() > 8 {
        return Ok(None);
    }
    let mut padded = [0u8; 8];
    padded[..name.len()].copy_from_slice(name.as_bytes());
    let pe = u32_at(b, 0x3c).ok_or(SectionError::NotPe32)? as usize;
    let magic_at = pe.checked_add(24).ok_or(SectionError::NotPe32)?;
    if u32_at(b, pe) != Some(0x4550) || u16_at(b, magic_at) != Some(0x10b) {
        return Err(SectionError::NotPe32);
    }
    let count = u16_at(b, pe.checked_add(6).ok_or(SectionError::Truncated)?)
        .ok_or(SectionError::Truncated)? as usize;
    let optional = u16_at(b, pe.checked_add(20).ok_or(SectionError::Truncated)?)
        .ok_or(SectionError::Truncated)? as usize;
    let table = pe
        .checked_add(24)
        .and_then(|t| t.checked_add(optional))
        .ok_or(SectionError::Truncated)?;
    let mut found = None;
    for i in 0..count {
        let h = table
            .checked_add(i.checked_mul(40).ok_or(SectionError::Truncated)?)
            .ok_or(SectionError::Truncated)?;
        let end = h.checked_add(40).ok_or(SectionError::Truncated)?;
        if b.get(h..end).is_none() {
            return Err(SectionError::Truncated);
        }
        if b.get(h..h.checked_add(8).ok_or(SectionError::Truncated)?) == Some(padded.as_slice()) {
            if found.is_some() {
                return Err(SectionError::Duplicate);
            }
            let virtual_size = u32_at(b, h.checked_add(8).ok_or(SectionError::Truncated)?)
                .ok_or(SectionError::Truncated)? as usize;
            let raw = u32_at(b, h.checked_add(16).ok_or(SectionError::Truncated)?)
                .ok_or(SectionError::Truncated)? as usize;
            let ptr = u32_at(b, h.checked_add(20).ok_or(SectionError::Truncated)?)
                .ok_or(SectionError::Truncated)? as usize;
            let len = if virtual_size == 0 {
                raw
            } else {
                virtual_size.min(raw)
            };
            let data_end = ptr.checked_add(len).ok_or(SectionError::Truncated)?;
            found = Some(b.get(ptr..data_end).ok_or(SectionError::Truncated)?);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{pe_image as image, pe_image_with_sections as sections};

    #[test]
    fn reads_export_names_and_checks_the_unit_pair() {
        let ok = exports(&image(&["init", "shutdown"], 0x10b)).unwrap();
        assert!(is_unit(&ok));
        let extra = exports(&image(&["DllMain", "init", "shutdown"], 0x10b)).unwrap();
        assert!(!is_unit(&extra));
        assert_eq!(exports(&image(&[], 0x10b)), Some(vec![]));
        assert_eq!(exports(&image(&["init"], 0x20b)), None);
        assert_eq!(exports(b"MZ"), None);
        let mut bad = image(&["init"], 0x10b);
        bad[0x240..0x244].copy_from_slice(&0x9000u32.to_le_bytes());
        assert_eq!(exports(&bad), None);
    }

    #[test]
    fn section_returns_the_named_bytes_without_padding() {
        let b = sections(&[(".text", &[0x90; 10], 10), (".cwset", b"CWSET-DATA", 10)]);
        assert_eq!(section(&b, ".cwset"), Ok(Some(&b"CWSET-DATA"[..])));
        assert_eq!(section(&b, ".text").unwrap().unwrap().len(), 10);
        assert_eq!(section(&b, ".rsrc"), Ok(None));
        assert_eq!(section(&b, ".toolongname"), Ok(None));
        let zero_virtual = sections(&[(".cwset", b"AB", 0)]);
        assert_eq!(
            section(&zero_virtual, ".cwset").unwrap().unwrap().len(),
            0x200
        );
    }

    #[test]
    fn section_refuses_duplicates_truncation_and_other_images() {
        let dup = sections(&[(".cwset", b"A", 1), (".cwset", b"B", 1)]);
        assert_eq!(section(&dup, ".cwset"), Err(SectionError::Duplicate));
        let b = sections(&[(".cwset", b"CWSET-DATA", 10)]);
        assert_eq!(section(&b[..0x400], ".cwset"), Err(SectionError::Truncated));
        let mut plus = b.clone();
        plus[0x80 + 24..0x80 + 26].copy_from_slice(&0x20bu16.to_le_bytes());
        assert_eq!(section(&plus, ".cwset"), Err(SectionError::NotPe32));
        assert_eq!(section(b"MZ", ".cwset"), Err(SectionError::NotPe32));
        assert_eq!(exports(&b), Some(vec![]), "export reading is unchanged");
    }
}
