use super::*;

#[test]
fn the_section_name_carries_kind_layout_game_and_pid() {
    let name = section_name("hub", 1, 1, 0x1234);
    assert_eq!(name.last(), Some(&0));
    assert_eq!(
        String::from_utf16(&name[..name.len() - 1]).unwrap(),
        "Local\\crystalworkshop-ext-sdk.hub.1.1.00001234"
    );
}

#[test]
fn the_menu_section_name_is_unchanged() {
    // Released units (0.2..0.4) map exactly this name.
    let name = crate::menu::registry::section_name(2, 0xabc);
    assert_eq!(
        String::from_utf16(&name[..name.len() - 1]).unwrap(),
        "Local\\crystalworkshop-ext-sdk.menu.1.2.00000abc"
    );
    assert_eq!(name, section_name("menu", 1, 2, 0xabc));
}

#[test]
fn a_fresh_header_is_filled_then_checked() {
    let mut h = Header::default();
    assert_eq!(h.prepare(7, 1, 64, 1), Ok(true));
    assert_eq!(
        h,
        Header {
            magic: 7,
            layout: 1,
            size: 64,
            game: 1
        }
    );
    assert_eq!(h.prepare(7, 1, 64, 1), Ok(false));
    assert_eq!(h.prepare(7, 1, 64, 2), Err(SectionError::Game(1)));
    let layout = SectionError::Layout {
        magic: 7,
        layout: 1,
        size: 64,
    };
    assert_eq!(h.prepare(7, 2, 64, 1), Err(layout));
    assert_eq!(h.prepare(7, 1, 65, 1), Err(layout));
    assert_eq!(h.prepare(8, 1, 64, 1), Err(layout));
}

#[test]
fn errors_name_what_is_wrong() {
    assert!(
        SectionError::Section
            .to_string()
            .contains("could not be mapped")
    );
    assert!(
        SectionError::Layout {
            magic: 1,
            layout: 2,
            size: 3
        }
        .to_string()
        .contains("layout 2, 3 bytes")
    );
    assert!(SectionError::Game(3).to_string().contains("game 3"));
}

#[test]
fn the_lock_guards_the_table_and_put_cuts_to_fit() {
    // SAFETY: an integer table.
    let shared: Shared<[u32; 2]> = unsafe { Shared::zeroed() };
    {
        let mut t = shared.lock();
        t[1] = 5;
    }
    assert_eq!(shared.lock()[1], 5);
    // SAFETY: as above.
    let s: &'static Shared<[u32; 2]> = Box::leak(Box::new(unsafe { Shared::zeroed() }));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(move || {
                for _ in 0..1000 {
                    s.lock()[0] += 1;
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(s.lock()[0], 4000);
    let mut out = [0xffu8; 4];
    put(&mut out, "abcdef");
    assert_eq!(out, *b"abc\0");
}
