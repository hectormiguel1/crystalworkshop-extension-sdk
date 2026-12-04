use super::*;
use crate::abi::{GAME_XIII, level};
use crate::host::Host;
use crate::log::Tag;
use crate::testing::{FakeHost, FakeImage};

#[test]
fn bounds_and_addresses() {
    let image = Image {
        base: 0x40_0000,
        size: 0x1000,
    };
    assert!(image.contains(0xff0, 0x10));
    assert!(!image.contains(0xff0, 0x11));
    assert!(!image.contains(u32::MAX, usize::MAX));
    assert!(image.holds(0x40_0fff) && !image.holds(0x40_1000) && !image.holds(0x3f_ffff));
    assert_eq!(image.address(0x10), 0x40_0010);
    assert_eq!(Image::default().size, 0);
}

mod life {
    crate::lifecycle! { host: HOST }
}

/// A lifecycle whose host is never set.
mod unset {
    crate::lifecycle! { host: HOST }
}

const TAG: Tag = Tag::new("test unit", "1.2.3");

/// A fake host whose log lines reach [`FakeHost::lines`] through the
/// lifecycle's `log`. `life::HOST` is shared by the tests running in
/// parallel, so the context it points at is never freed; the fake's log
/// writes to the calling thread's lines, whichever context the slot holds.
fn host() {
    let fake = std::mem::ManuallyDrop::new(FakeHost::new(GAME_XIII));
    life::HOST.set(&unsafe { Host::from_raw(fake.context()) }.unwrap());
}

fn image() -> FakeImage {
    let code = FakeImage::new();
    code.put(0x10, &[1, 2, 3]);
    code.put(0x20, &[4, 5]);
    code.put(0x30, &[6]);
    code
}

#[test]
fn a_group_is_written_in_order_and_restored_while_it_is_ours() {
    host();
    let ledger = Ledger::new(TAG, life::log);
    let code = image();
    assert!(ledger.is_empty());
    assert_eq!(
        ledger.write_group(&code, &[(0x10, vec![9, 9, 9]), (0x20, vec![8, 8])]),
        Ok(())
    );
    assert_eq!(ledger.write_group(&code, &[(0x30, vec![7])]), Ok(()));
    assert_eq!((ledger.len(), code.writes()), (3, 3));
    assert_eq!(
        (code.get(0x10, 3), code.get(0x20, 2)),
        (vec![9, 9, 9], vec![8, 8])
    );
    // Another writer changed 0x20: its bytes stay.
    code.put(0x20, &[0xcc, 0xcc]);
    assert!(ledger.restore_all(&code));
    assert_eq!(code.get(0x10, 3), [1, 2, 3]);
    assert_eq!(code.get(0x20, 2), [0xcc, 0xcc]);
    assert_eq!(code.get(0x30, 1), [6]);
    assert!(ledger.is_empty() && ledger.restore_all(&code));
    assert!(FakeHost::lines().is_empty());
}

#[test]
fn a_failed_write_rolls_its_group_back_and_names_the_site() {
    host();
    let ledger = Ledger::new(TAG, life::log);
    let code = image();
    code.fail_write(1);
    assert_eq!(
        ledger.write_group(&code, &[(0x10, vec![9, 9, 9]), (0x20, vec![8, 8])]),
        Err(0x20)
    );
    assert_eq!((code.get(0x10, 3), ledger.len()), (vec![1, 2, 3], 0));
    // An unreadable site is never written.
    let before = code.writes();
    assert_eq!(ledger.write_group(&code, &[(0x40, vec![1])]), Err(0x40));
    assert_eq!(code.writes(), before);
    // The rollback itself fails: logged.
    code.fail_write(4);
    code.fail_write(5);
    assert_eq!(
        ledger.write_group(&code, &[(0x30, vec![7]), (0x10, vec![9, 9, 9])]),
        Err(0x10)
    );
    assert!(FakeHost::logged(
        "test unit 1.2.3: rollback at RVA 0x30 failed"
    ));
    assert_eq!(FakeHost::lines()[0].0, level::ERROR);
}

#[test]
fn a_site_that_cannot_be_restored_is_logged_and_forgotten() {
    host();
    let ledger = Ledger::new(TAG, life::log);
    let code = image();
    assert_eq!(
        ledger.write_group(&code, &[(0x10, vec![9, 9, 9]), (0x30, vec![7])]),
        Ok(())
    );
    code.fail_writes(true);
    assert!(!ledger.restore_all(&code));
    assert!(FakeHost::logged(
        "test unit 1.2.3: the site at RVA 0x30 could not be restored"
    ));
    assert!(FakeHost::logged(
        "the site at RVA 0x10 could not be restored"
    ));
    assert!(ledger.is_empty());
    code.fail_writes(false);
    assert_eq!(ledger.write_group(&code, &[(0x30, vec![5])]), Ok(()));
    ledger.forget();
    assert!(ledger.is_empty() && ledger.restore_all(&code));
    assert_eq!(code.get(0x30, 1), [5]);
    // Without a host the lines are dropped.
    assert!(life::log_enabled(level::ERROR));
    assert!(unset::log_enabled(level::ERROR));
    unset::log(level::ERROR, "dropped");
    assert!(!FakeHost::logged("dropped"));
}

crate::sites! {
    const SITES = {
        "A" @ 0x10 = [1, 2, 3], call;
        "B" @ 0x20 = [4, 5], anchor;
    }
}

#[test]
fn the_fake_image_is_seeded_from_site_tables() {
    let code = FakeImage::with(&[SITES]);
    assert!(code.holds(&[SITES]));
    let mut out = [0u8; 2];
    assert!(code.read(0x20, &mut out) && out == [4, 5]);
    assert!(!code.read(0x21, &mut out), "0x22 was never seeded");
    code.remove(0x20, 1);
    assert!(!code.holds(&[SITES]));
    assert_eq!(code.get(0x20, 2), [0, 5]);
    assert!(code.write(0x20, &[4]) && code.holds(&[SITES]));
    code.fail_writes(true);
    assert!(!code.write(0x20, &[0]));
    assert_eq!(code.writes(), 2);
}
