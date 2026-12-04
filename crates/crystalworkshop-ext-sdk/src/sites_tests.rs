use super::*;
use crate::testing::FakeMemory;

const HEAD: [u8; 9] = [0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x60, 0x89, 0x4D, 0xA0];
const IMAGE: Image = Image {
    base: 0x40_0000,
    size: 0x10_0000,
};
/// `jmp rel32` from 0x43e6e0 to 0x7000_0000 (outside the image).
const ENTRY: usize = 0x43_e6e0;
const DEST: usize = 0x7000_0000;

fn rel32(entry: usize, dest: usize) -> [u8; 5] {
    let rel = (dest as u32).wrapping_sub(entry as u32 + 5);
    let b = rel.to_le_bytes();
    [0xE9, b[0], b[1], b[2], b[3]]
}

fn detoured(jump: &[u8]) -> Vec<u8> {
    let mut found = HEAD.to_vec();
    found[..jump.len()].copy_from_slice(jump);
    found
}

fn memory() -> FakeMemory {
    FakeMemory {
        executable: vec![(DEST, 0x1000)],
        dwords: vec![(0x6000_0000, DEST as u32)],
    }
}

#[test]
fn classify_matches_the_shared_head_policy() {
    let m = memory();
    assert_eq!(classify(ENTRY, &HEAD, &HEAD, IMAGE, &m), Verdict::Retail);
    let rel = detoured(&rel32(ENTRY, DEST));
    assert_eq!(
        classify(ENTRY, &HEAD, &rel, IMAGE, &m),
        Verdict::Foreign {
            jump: Jump::Rel32,
            dest: DEST
        }
    );
    let indirect = detoured(&[0xFF, 0x25, 0x00, 0x00, 0x00, 0x60]);
    assert_eq!(
        classify(ENTRY, &HEAD, &indirect, IMAGE, &m),
        Verdict::Foreign {
            jump: Jump::Indirect,
            dest: DEST
        }
    );
    // Unreadable indirection slot, destination inside the image, not
    // executable, null, a changed byte after the jump, a short head, a
    // different length, and plain other bytes are all mismatches.
    let unreadable = detoured(&[0xFF, 0x25, 0x04, 0x00, 0x00, 0x60]);
    let inside = detoured(&rel32(ENTRY, 0x40_1000));
    let not_exec = detoured(&rel32(ENTRY, 0x7100_0000));
    let null = detoured(&rel32(ENTRY, 0));
    let mut tail = rel.clone();
    tail[8] ^= 1;
    for found in [
        &unreadable,
        &inside,
        &not_exec,
        &null,
        &tail,
        &HEAD[..8].to_vec(),
        &vec![0x90; 9],
    ] {
        assert_eq!(
            classify(ENTRY, &HEAD, found, IMAGE, &m),
            Verdict::Mismatch,
            "{found:x?}"
        );
    }
    let five = &HEAD[..5];
    assert_eq!(
        classify(ENTRY, five, &rel32(ENTRY, DEST), IMAGE, &m),
        Verdict::Mismatch
    );
    assert_eq!(
        classify(ENTRY, &HEAD, &rel, IMAGE, &NoForeignCode),
        Verdict::Mismatch
    );
    assert_eq!(NoForeignCode.read_u32(0), None);
    assert_eq!((Jump::Rel32.size(), Jump::Indirect.size()), (5, 6));
    assert_eq!(
        (Jump::Rel32.text(), Jump::Indirect.text()),
        ("jmp rel32", "jmp [abs32]")
    );
}

#[test]
fn only_call_sites_admit_a_foreign_detour() {
    let foreign = Verdict::Foreign {
        jump: Jump::Rel32,
        dest: DEST,
    };
    for (kind, want) in [
        (SiteKind::Call, true),
        (SiteKind::Hook, false),
        (SiteKind::Anchor, false),
    ] {
        assert!(admits(kind, Verdict::Retail));
        assert_eq!(admits(kind, foreign), want);
        assert!(!admits(kind, Verdict::Mismatch));
    }
}

sites! {
    /// Test table: all byte forms, all kinds.
    const TABLE = {
        "call head" @ 0x3e6e0 = [0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x60, 0x89, 0x4D, 0xA0], call;
        "hook head" @ 0x3e6e0 = HEAD, hook;
        "anchor" @ (0x100 + 0x10) = b"\x01\x02", anchor;
        "slice expr" @ 0x200 = { HEAD.split_at(3).0 } anchor;
    }
}

fn reader(image: &[u8]) -> impl Fn(u32, &mut [u8]) -> bool + '_ {
    move |rva, out| match image.get(rva as usize..rva as usize + out.len()) {
        Some(src) => {
            out.copy_from_slice(src);
            true
        }
        None => false,
    }
}

fn image_bytes() -> Vec<u8> {
    let mut image = vec![0xCC; 0x4_0000];
    for s in TABLE {
        image[s.rva as usize..s.rva as usize + s.bytes.len()].copy_from_slice(s.bytes);
    }
    image
}

#[test]
fn verify_reports_problems_and_accepted_detours() {
    assert_eq!(TABLE.len(), 4);
    assert_eq!(TABLE[2].rva, 0x110);
    assert_eq!(TABLE[3].bytes, &HEAD[..3]);
    let mut image = image_bytes();
    let mut seen = Vec::new();
    let summary = verify(TABLE, IMAGE, &reader(&image), &memory(), &mut |s, f| {
        seen.push((s.name, f))
    });
    assert!(summary.passed() && seen.is_empty());
    assert_eq!(summary, Summary::default());
    // Another component detours the head: the call site accepts it, the
    // hook site refuses to stomp it.
    image[0x3e6e0..0x3e6e5].copy_from_slice(&rel32(ENTRY, DEST));
    image[0x110] = 9;
    let summary = verify(TABLE, IMAGE, &reader(&image), &memory(), &mut |s, f| {
        seen.push((s.name, f))
    });
    assert_eq!(
        summary,
        Summary {
            failed: 2,
            foreign: 2
        }
    );
    assert!(!summary.passed());
    let foreign = Finding::Foreign {
        jump: Jump::Rel32,
        dest: DEST,
    };
    let occupied = Finding::Problem(Problem::Occupied {
        jump: Jump::Rel32,
        dest: DEST,
    });
    assert_eq!(
        seen,
        [
            ("call head", foreign),
            ("hook head", occupied),
            ("anchor", Finding::Problem(Problem::Bytes))
        ]
    );
    // A short image and an unreadable one.
    let small = Image {
        base: IMAGE.base,
        size: 0x150,
    };
    let mut out = Vec::new();
    let summary = verify(
        TABLE,
        small,
        &reader(&image),
        &NoForeignCode,
        &mut |_, f| out.push(f),
    );
    assert_eq!(summary.failed, 4);
    assert!(out.contains(&Finding::Problem(Problem::OutsideImage)));
    let summary = verify(TABLE, IMAGE, &|_, _| false, &NoForeignCode, &mut |_, _| {});
    assert_eq!(summary.failed, TABLE.len());
    let long = Site {
        name: "too long",
        rva: 0,
        bytes: &[0; MAX_SITE_BYTES + 1],
        kind: SiteKind::Anchor,
    };
    assert_eq!(
        check(&long, IMAGE, &reader(&image), &NoForeignCode),
        Err(Problem::OutsideImage)
    );
    assert!(!check_table(&[long]));
    assert!(!check_table(&[Site { bytes: &[], ..long }]));
    assert!(check_table(TABLE));
}

#[test]
fn problems_and_bytes_display() {
    assert_eq!(
        Problem::OutsideImage.to_string(),
        "outside the loaded image"
    );
    assert_eq!(
        Problem::Bytes.to_string(),
        "bytes differ from the verified build"
    );
    assert_eq!(
        Problem::Occupied {
            jump: Jump::Indirect,
            dest: 0x1234
        }
        .to_string(),
        "already hooked by another component (jmp [abs32] -> 0x00001234); not overwritten"
    );
    assert_eq!(hex_bytes(&[0x0f, 0xb6, 0x45]).to_string(), "0f b6 45");
    assert_eq!(hex_bytes(&[]).to_string(), "");
}

#[test]
fn verify_logged_names_the_unit_scope_and_bytes() {
    use crate::abi::{GAME_XIII, level};
    use crate::host::Host;
    use crate::log::Tag;
    use crate::testing::{FakeHost, FakeImage};
    crate::sites! {
        const TABLE = {
            "Long" @ 0x10 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18], call;
            "Head" @ ENTRY_RVA = HEAD, call;
        }
    }
    const ENTRY_RVA: u32 = (ENTRY - 0x40_0000) as u32;
    const TAG: Tag = Tag::new("unit", "0.1.0");
    let fake = FakeHost::new(GAME_XIII);
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    let code = FakeImage::with(&[TABLE]);
    let m = memory();
    assert!(passes(TABLE, host.image(), &code, &m));
    assert!(verify_logged(&host, TAG, "core", TABLE, &code, &m));
    assert!(FakeHost::lines().is_empty());
    // Another build: every byte of the long site is shown.
    code.put(0x10 + 17, &[0xcc]);
    assert!(!passes(TABLE, host.image(), &code, &m));
    assert!(!verify_logged(&host, TAG, "core", TABLE, &code, &m));
    assert!(
        FakeHost::logged(
            "unit 0.1.0: core: Long @ 0x00400010: bytes differ from the verified build (found [01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 0e 0f 10 11 cc], expected [01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 0e 0f 10 11 12])"
        ),
        "{:?}",
        FakeHost::lines()
    );
    assert_eq!(FakeHost::lines()[0].0, level::ERROR);
    // An unreadable site shows nothing found; no scope, no scope text.
    code.remove(0x10, 1);
    assert!(!verify_logged(&host, TAG, "", TABLE, &code, &m));
    assert!(FakeHost::logged("unit 0.1.0: Long @ 0x00400010: "));
    assert!(FakeHost::logged("(found [], expected [01 02"));
    // Another component's detour on the hook is accepted and logged.
    code.put(0x10, &[1]);
    code.put(0x10 + 17, &[18]);
    code.put(ENTRY_RVA, &rel32(ENTRY, DEST));
    assert!(verify_logged(
        &host,
        TAG,
        "XIII-2 Steam: core",
        TABLE,
        &code,
        &m
    ));
    assert!(
        FakeHost::logged(
            "unit 0.1.0: XIII-2 Steam: core: Head @ 0x0043e6e0: another component's detour (jmp rel32 -> 0x70000000); called through it"
        ),
        "{:?}",
        FakeHost::lines()
    );
    assert!(passes(TABLE, host.image(), &code, &m));
}

// `sub esp,0x50; mov eax,[0x023a90dc]` read at the preferred base 0x400000,
// a relocated dword at offset 4; a site with none.
const MOVED_HEAD: [u8; 8] = [0x83, 0xec, 0x50, 0xa1, 0xdc, 0x90, 0x3a, 0x02];
sites! {
    const ABS = {
        "abs head" @ 0x4_4f20 = MOVED_HEAD, call;
        "plain" @ 0x4_5000 = [0x6a, 0x00, 0x8b, 0xcb], hook;
    }
}
const ABS_RELOCS: Relocs = Relocs::new(0x40_0000, &[0x4_4f24]);
const _: () = assert!(check_relocs(&[ABS], &ABS_RELOCS));

fn at(base: usize) -> Image {
    Image {
        base,
        size: 0x500_0000,
    }
}

#[test]
fn relocs_move_the_listed_dwords_by_the_load_distance() {
    assert_eq!(Relocs::NONE.delta(at(0xe4_0000)), 0);
    assert_eq!(ABS_RELOCS.delta(at(0x40_0000)), 0);
    assert_eq!(ABS_RELOCS.delta(at(0xe4_0000)), 0xa4_0000);
    // Below the preferred base the distance wraps (two's complement).
    assert_eq!(ABS_RELOCS.delta(at(0x10_0000)), 0xffd0_0000);
    assert_eq!(ABS_RELOCS.offsets(&ABS[0]).collect::<Vec<_>>(), [4]);
    assert_eq!(ABS_RELOCS.offsets(&ABS[1]).count(), 0);
    let mut out = [0u8; 8];
    assert_eq!(
        ABS_RELOCS.expected(&ABS[0], at(0x40_0000), &mut out),
        MOVED_HEAD
    );
    assert_eq!(
        ABS_RELOCS.expected(&ABS[0], at(0xe4_0000), &mut out),
        [0x83, 0xec, 0x50, 0xa1, 0xdc, 0x90, 0xde, 0x02]
    );
    assert_eq!(
        ABS_RELOCS.expected(&ABS[0], at(0x1000_0000), &mut out),
        [0x83, 0xec, 0x50, 0xa1, 0xdc, 0x90, 0xfa, 0x11]
    );
    // A short buffer cuts the bytes; a dword cut off is left as it is.
    let mut short = [0u8; 6];
    assert_eq!(
        ABS_RELOCS.expected(&ABS[0], at(0xe4_0000), &mut short),
        &MOVED_HEAD[..6]
    );
    let mut b = [1, 2, 3];
    relocate(&mut b, [0, usize::MAX], 5);
    assert_eq!(b, [1, 2, 3]);
}

#[test]
fn reloc_tables_must_be_ascending_and_inside_a_site() {
    assert!(check_relocs(&[ABS], &Relocs::NONE));
    assert!(check_relocs(&[], &Relocs::NONE));
    // Straddling the end of a site, outside every site, descending, or
    // without a preferred base: rejected.
    assert!(!check_relocs(&[ABS], &Relocs::new(0x40_0000, &[0x4_4f25])));
    assert!(!check_relocs(&[ABS], &Relocs::new(0x40_0000, &[0x4_4f1f])));
    assert!(!check_relocs(&[ABS], &Relocs::new(0x40_0000, &[0x9_0000])));
    assert!(!check_relocs(
        &[ABS],
        &Relocs::new(0x40_0000, &[0x4_5000, 0x4_4f24])
    ));
    assert!(!check_relocs(&[ABS], &Relocs::new(0, &[0x4_4f24])));
    assert!(check_relocs(
        &[TABLE, ABS],
        &Relocs::new(0x40_0000, &[0x4_4f24, 0x4_5000])
    ));
}

#[test]
fn rebased_verification_follows_the_loaded_base() {
    use crate::testing::FakeImage;
    for base in [0x40_0000usize, 0xe4_0000, 0x1000_0000] {
        let code = FakeImage::with(&[ABS]);
        code.relocate(&ABS_RELOCS, base);
        let image = at(base);
        let read = |rva: u32, out: &mut [u8]| crate::image::Code::read(&code, rva, out);
        assert!(
            passes_rebased(ABS, image, &ABS_RELOCS, &code, &NoForeignCode),
            "{base:#x}"
        );
        assert_eq!(
            check_rebased(&ABS[0], image, &ABS_RELOCS, &read, &NoForeignCode),
            Ok(Verdict::Retail)
        );
        // The plain comparison only holds at the preferred base.
        assert_eq!(passes(ABS, image, &code, &NoForeignCode), base == 0x40_0000);
        // A relocated address that points elsewhere is still another build.
        code.put(0x4_4f24, &[0xdd]);
        assert!(!passes_rebased(
            ABS,
            image,
            &ABS_RELOCS,
            &code,
            &NoForeignCode
        ));
        // An unrelocated copy (the bytes as read at the preferred base) fails
        // wherever the image moved.
        code.put(0x4_4f20, &MOVED_HEAD);
        assert_eq!(
            passes_rebased(ABS, image, &ABS_RELOCS, &code, &NoForeignCode),
            base == 0x40_0000
        );
    }
    // A foreign detour over a relocated head is compared after the jump.
    let base = 0xe4_0000;
    let code = FakeImage::with(&[ABS]);
    code.relocate(&ABS_RELOCS, base);
    let entry = base + 0x4_4f20;
    code.put(0x4_4f20, &rel32(entry, DEST));
    let read = |rva: u32, out: &mut [u8]| crate::image::Code::read(&code, rva, out);
    assert_eq!(
        check_rebased(&ABS[0], at(base), &ABS_RELOCS, &read, &memory()),
        Ok(Verdict::Foreign {
            jump: Jump::Rel32,
            dest: DEST
        })
    );
    let mut seen = Vec::new();
    let s = verify_rebased(ABS, at(base), &ABS_RELOCS, &read, &memory(), &mut |s, f| {
        seen.push((s.name, f))
    });
    assert_eq!((s.failed, s.foreign), (0, 1));
    assert_eq!(
        seen,
        [(
            "abs head",
            Finding::Foreign {
                jump: Jump::Rel32,
                dest: DEST
            }
        )]
    );
}

#[test]
fn rebased_log_lines_show_the_relocated_expected_bytes() {
    use crate::abi::GAME_XIII_2;
    use crate::host::Host;
    use crate::log::Tag;
    use crate::testing::{FakeHost, FakeImage};
    let mut fake = FakeHost::new(GAME_XIII_2);
    fake.context_mut().game_base = 0xe4_0000;
    fake.context_mut().game_size = 0x500_0000;
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    let code = FakeImage::with(&[ABS]);
    code.relocate(&ABS_RELOCS, 0xe4_0000);
    let tag = Tag::new("unit", "0.2.2");
    assert!(verify_logged_rebased(
        &host,
        tag,
        "core",
        ABS,
        &ABS_RELOCS,
        &code,
        &NoForeignCode
    ));
    assert!(FakeHost::lines().is_empty());
    // Unrelocated: the plain check names the moved operand.
    assert!(!verify_logged(
        &host,
        tag,
        "core",
        ABS,
        &code,
        &NoForeignCode
    ));
    assert!(
        FakeHost::logged(
            "unit 0.2.2: core: abs head @ 0x00e84f20: bytes differ from the verified build (found [83 ec 50 a1 dc 90 de 02], expected [83 ec 50 a1 dc 90 3a 02])"
        ),
        "{:?}",
        FakeHost::lines()
    );
    code.put(0x4_4f26, &[0x3b]);
    assert!(!verify_logged_rebased(
        &host,
        tag,
        "core",
        ABS,
        &ABS_RELOCS,
        &code,
        &NoForeignCode
    ));
    assert!(
        FakeHost::logged(
            "abs head @ 0x00e84f20: bytes differ from the verified build (found [83 ec 50 a1 dc 90 3b 02], expected [83 ec 50 a1 dc 90 de 02])"
        ),
        "{:?}",
        FakeHost::lines()
    );
}
