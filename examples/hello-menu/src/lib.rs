//! A Crux extension unit that adds one entry, "Hello", to the main menu
//! (the pause menu in FINAL FANTASY XIII) of FINAL FANTASY XIII, XIII-2 and
//! LIGHTNING RETURNS (Steam), built on `crystalworkshop-ext-sdk`'s `menu` module:
//!
//! * choosing it opens the game's notice window with a greeting;
//! * its help line counts how often it was chosen this session;
//! * in LIGHTNING RETURNS, a **"Hello notice"** setting under
//!   Configuration → Mod Settings (Crux's menu, fed by a `settings!`
//!   provider for that game) turns the notice window on or off; the choice
//!   is kept in the mod's host storage (`mod-state.dat`), never in the
//!   game's configuration or saves;
//! * nothing is written to the game's saves (the SDK answers the entry
//!   before the game's own decide code, which would mark it as seen).
//!
//! Everything below the exports is plain, host-testable Rust.
use core::fmt::Write as _;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use crystalworkshop_ext_sdk::log::Line;
use crystalworkshop_ext_sdk::menu::{self, Entry, Selected};
use crystalworkshop_ext_sdk::prelude::*;
use crystalworkshop_ext_sdk::storage::Region;
use std::sync::Mutex;

/// What the unit needs from the host: any of the three games.
pub const NEEDS: Requirements = Requirements {
    game: None,
    services: &[Service::Log],
    image: true,
};

/// The greeting in the notice window.
pub const GREETING: &str = "Hello from the example unit!";

/// The menu entry. Labels and help texts are literal ASCII here; a mod
/// that ships ZTR texts passes their keys (`$...`) instead, so they follow
/// the game's language.
pub const ENTRY: Entry<'static> = Entry {
    label: "Hello",
    help: "Says hello from the example unit.",
    on_select: greet,
};

/// The storage region ID.
pub const ID: &str = "example.hello-menu";

crystalworkshop_ext_sdk::settings! {
    /// The "Hello notice" setting in Crux's Mod Settings menu (LIGHTNING
    /// RETURNS; a provider names one game).
    pub mod notice_menu {
        id: ID,
        name: "Hello Menu",
        author: "Example",
        release: "0.1.0",
        help: "The example unit's main-menu entry.",
        game: abi::GAME_LR,
        controls: |b| b
            .section("general", "General", "")
            .checkbox("notice", "Hello notice", "Whether the Hello entry opens a notice window.",
                || NOTICE.load(Ordering::Relaxed),
                |on| set_notice(i32::from(on))),
    }
}

/// The persisted record (schema 1).
#[derive(Clone, Debug, PartialEq, crystalworkshop_ext_sdk::PackedRecord)]
#[packed(version = 1, schema = 1)]
pub struct Saved {
    /// "Hello notice": open the notice window.
    #[packed(default = 1)]
    pub notice: bool,
}

static CHOSEN: AtomicU32 = AtomicU32::new(0);
static NOTICE: AtomicBool = AtomicBool::new(true);
static HOST: HostSlot = HostSlot::new();
/// This session's storage region (none when the host has no storage).
static REGION: Mutex<Option<Region>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(0);

/// The entry's function: runs on the game thread when the player chooses
/// "Hello".
pub fn greet(selected: &Selected) {
    let n = CHOSEN.fetch_add(1, Ordering::Relaxed) + 1;
    let notice = if !NOTICE.load(Ordering::Relaxed) {
        "off"
    } else {
        match selected.show_message(GREETING) {
            Ok(()) => "shown",
            Err(_) => "refused",
        }
    };
    let mut help = Line::<64>::new();
    let _ = write!(help, "Chosen {n} time(s) this session.");
    let _ = selected.set_help(help.as_str());
    if let Some(host) = HOST.get() {
        host.info(format_args!("hello-menu: chosen ({n}), notice {notice}"));
    }
}

/// Times the entry was chosen this session.
pub fn chosen() -> u32 {
    CHOSEN.load(Ordering::Relaxed)
}

/// The "Hello notice" row's value: 1 on, 0 off.
pub fn notice_value() -> i32 {
    i32::from(NOTICE.load(Ordering::Relaxed))
}

/// The player changed "Hello notice": keep it, in host storage when the
/// host has it.
pub fn set_notice(value: i32) {
    NOTICE.store(value != 0, Ordering::Relaxed);
    let Some(region) = *REGION.lock().unwrap_or_else(|e| e.into_inner()) else {
        return;
    };
    let saved = Saved { notice: value != 0 };
    let outcome = saved
        .encode()
        .ok_or(abi::status::INVALID_ARGUMENT)
        .and_then(|bytes| {
            region.write(
                REVISION.load(Ordering::Relaxed),
                Saved::LAYOUT.schema,
                &bytes,
            )
        });
    let host = HOST.get();
    match outcome {
        Ok(info) => {
            REVISION.store(info.revision, Ordering::Relaxed);
            let state = if saved.notice { "on" } else { "off" };
            host.inspect(|h| h.info(format_args!("hello-menu: notice {state}")));
        }
        Err(rc) => {
            host.inspect(|h| h.warn(format_args!("hello-menu: storage write failed ({rc})")));
        }
    }
}

/// Load the stored "Hello notice" (on by default).
fn load(init: &Init) -> Result<(), InitError> {
    let host = init.host();
    let region = init.storage(ID).map_err(|why| {
        host.error(format_args!("hello-menu: {why}"));
        InitError::REFUSED
    })?;
    REVISION.store(0, Ordering::Relaxed);
    let Some(region) = region else {
        return Ok(());
    };
    let saved = match region.read_all() {
        Ok(Some((info, bytes))) => {
            REVISION.store(info.revision, Ordering::Relaxed);
            Saved::load(info.schema, &bytes)
        }
        Ok(None) => None,
        Err(rc) => {
            host.warn(format_args!("hello-menu: storage unreadable ({rc})"));
            None
        }
    };
    NOTICE.store(
        saved.unwrap_or_else(Saved::defaults).notice,
        Ordering::Relaxed,
    );
    *REGION.lock().unwrap_or_else(|e| e.into_inner()) = Some(region);
    Ok(())
}

/// The unit's init: add the entry, or refuse (and log why).
pub fn start(init: &Init) -> InitResult {
    let host = init.host();
    host.require(&NEEDS).map_err(|why| {
        host.error(format_args!("hello-menu: {why}"));
        InitError::UNUSABLE_CONTEXT
    })?;
    HOST.set(host);
    load(init)?;
    match menu::add_main_entry(host, &ENTRY) {
        Ok(id) => host.info(format_args!("hello-menu: entry {:#x} added", id.value())),
        Err(why) => {
            host.error(format_args!("hello-menu: no menu entry: {why}"));
            return Err(InitError::REFUSED);
        }
    }
    // The setting lives in Crux's Mod Settings menu, which shows only the
    // running game's providers.
    if host.game() == abi::GAME_LR {
        let registered = init
            .settings()
            .map_err(|e| e.to_string())
            .and_then(|settings| {
                let settings = settings.ok_or("no settings service")?;
                settings
                    .register(notice_menu::ID, notice_menu::query)
                    .map_err(|rc| format!("refused ({rc})"))
            });
        match registered {
            Ok(()) => host.info(format_args!("hello-menu: notice setting registered")),
            // The entry still works without its setting.
            Err(why) => host.warn(format_args!("hello-menu: no setting: {why}")),
        }
    }
    Ok(())
}

fn stop() {
    *REGION.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(host) = HOST.get() {
        let removed = menu::remove_all(host.game());
        host.info(format_args!(
            "hello-menu: shutdown ({removed} rows removed)"
        ));
    }
}

crystalworkshop_ext_sdk::ff13_unit! { init: start, shutdown: stop }

#[cfg(test)]
mod tests {
    use super::*;
    use crystalworkshop_ext_sdk::testing::{FakeGame, FakeHost};
    use crystalworkshop_ext_sdk::unit::run_init;

    /// The unit's statics (host slot, counter) are process-wide.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn the_entry_greets_in_every_game_and_never_touches_the_save() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        for (game, retail) in [
            (abi::GAME_XIII, 10),
            (abi::GAME_XIII_2, 14),
            (abi::GAME_LR, 10),
        ] {
            let fake = FakeGame::new(game);
            let host = fake.host();
            assert_eq!(unsafe { run_init(host.context(), start) }, 0);
            assert!(FakeHost::logged("hello-menu: entry 0x1000 added"));
            let rows = fake.open_menu(retail);
            assert_eq!(rows.last(), Some(&menu::FIRST_ID));
            fake.select(retail);
            fake.update_help();
            assert_eq!(
                fake.log().help.last().map(String::as_str),
                Some("Says hello from the example unit.")
            );
            let before = chosen();
            fake.decide();
            assert_eq!(chosen(), before + 1);
            assert_eq!(fake.log().messages, [GREETING]);
            assert!(FakeHost::logged("), notice shown"));
            assert!(fake.log().save_writes.is_empty());
            let help = format!("Chosen {} time(s) this session.", before + 1);
            assert_eq!(fake.log().help.last(), Some(&help));
            // The game's own rows still open their menus.
            fake.select(0);
            fake.decide();
            assert_eq!(fake.log().save_writes, [0]);
            stop();
            assert!(FakeHost::logged("hello-menu: shutdown (1 rows removed)"));
            assert_eq!(fake.open_menu(retail).len(), retail);
        }
    }

    /// The provider's "Hello notice" checkbox, as Crux's menu drives it.
    fn notice_control() -> &'static abi::SettingControl {
        let p = notice_menu::descriptor();
        let controls = unsafe { crystalworkshop_ext_sdk::settings::controls(p) };
        controls
            .iter()
            .find(|c| c.kind == abi::SETTING_CHECKBOX)
            .unwrap()
    }

    #[test]
    fn the_lr_notice_setting_turns_the_notice_off_and_keeps_it_in_host_storage() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let fake = FakeGame::new(abi::GAME_LR);
        let host = fake.host();
        assert_eq!(unsafe { run_init(host.context(), start) }, 0);
        assert!(FakeHost::logged("hello-menu: notice setting registered"));
        assert!(FakeHost::providers().iter().any(|p| p.0 == ID));
        // A LIGHTNING RETURNS provider only: XIII's menu never sees it.
        assert!(FakeHost::query(ID).is_none());
        let control = notice_control();
        let (read, write) = (control.read.unwrap(), control.write.unwrap());
        assert_eq!(unsafe { read(control.user) }, 1.0);
        unsafe { write(control.user, 0.0) };
        assert_eq!(notice_value(), 0);
        assert!(FakeHost::logged("hello-menu: notice off"));
        let region = FakeHost::regions()
            .into_iter()
            .find(|r| r.id == ID)
            .unwrap();
        assert_eq!(Saved::decode(&region.bytes), Some(Saved { notice: false }));
        // With the notice off, the entry only updates its help line.
        fake.open_menu(10);
        fake.select(10);
        fake.decide();
        assert!(fake.log().messages.is_empty());
        assert!(FakeHost::logged("), notice off"));
        assert!(fake.log().save_writes.is_empty());
        // Back on: a second write against the new revision.
        unsafe { write(control.user, 1.0) };
        assert_eq!(notice_value(), 1);
        let region = FakeHost::take_region(ID).unwrap();
        assert_eq!(Saved::decode(&region.bytes), Some(Saved { notice: true }));
        assert_eq!(region.revision, 2);
        stop();
        drop(fake);

        // The next session reads the stored value.
        set_notice(1);
        let fake = FakeGame::new(abi::GAME_LR);
        let host = fake.host();
        let off = Saved { notice: false }.encode().unwrap();
        FakeHost::seed_region(ID, Saved::LAYOUT.schema, &off);
        assert_eq!(unsafe { run_init(host.context(), start) }, 0);
        assert_eq!(notice_value(), 0);
        assert_eq!(
            unsafe { (notice_control().read.unwrap())(notice_control().user) },
            0.0
        );
        stop();
        NOTICE.store(true, Ordering::Relaxed);
    }

    #[test]
    fn storage_and_setting_refusals_are_logged() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Another unit took the provider ID; writes fail.
        fn squat(init: &Init) -> InitResult {
            let settings = init.settings().ok().flatten().ok_or(InitError::REFUSED)?;
            settings
                .register(ID, notice_menu::query)
                .map_err(|_| InitError::REFUSED)
        }
        let fake = FakeGame::new(abi::GAME_LR);
        let host = fake.host();
        assert_eq!(unsafe { run_init(host.context(), squat) }, 0);
        FakeHost::fail_services(0, abi::status::STATE_IO_ERROR, 0, 0);
        assert_eq!(unsafe { run_init(host.context(), start) }, 0);
        assert!(FakeHost::logged("hello-menu: no setting: refused"));
        set_notice(0);
        assert!(FakeHost::logged("hello-menu: storage write failed (-7)"));
        set_notice(1);
        stop();
        drop(fake);

        // A stored record the host cannot describe: defaults.
        let fake = FakeGame::new(abi::GAME_LR);
        let host = fake.host();
        let off = Saved { notice: false }.encode().unwrap();
        FakeHost::seed_region(ID, Saved::LAYOUT.schema, &off);
        FakeHost::info_size(4);
        assert_eq!(unsafe { run_init(host.context(), start) }, 0);
        assert!(FakeHost::logged("hello-menu: storage unreadable"));
        assert_eq!(notice_value(), 1);
        stop();
        drop(fake);

        // The region cannot be registered: init refuses.
        let fake = FakeGame::new(abi::GAME_LR);
        let host = fake.host();
        FakeHost::fail_services(abi::status::INVALID_ARGUMENT, 0, 0, 0);
        assert_eq!(unsafe { run_init(host.context(), start) }, 2);
        stop();
        drop(fake);

        NOTICE.store(true, Ordering::Relaxed);
    }

    #[test]
    fn refusals_are_logged() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // XIII-2 has two mod rows: two other mods took them.
        let fake = FakeGame::new(abi::GAME_XIII_2);
        let host = fake.host();
        let other = unsafe { Host::from_raw(host.context()) }.unwrap();
        fake.as_module(7);
        for label in ["A", "B"] {
            let entry = Entry { label, ..ENTRY };
            menu::add_main_entry(&other, &entry).unwrap();
        }
        fake.as_module(1);
        assert_eq!(unsafe { run_init(host.context(), start) }, 2);
        assert!(FakeHost::logged("all 2 mod rows of this menu are taken"));
        drop(fake);
        // Outside the game (no fake) there is no menu.
        let host = FakeHost::new(abi::GAME_XIII);
        if !cfg!(all(windows, target_arch = "x86")) {
            assert_eq!(unsafe { run_init(host.context(), start) }, 2);
            assert!(FakeHost::logged("not running inside the game"));
        }
        let mut host = FakeHost::new(9);
        host.context_mut().log = None;
        assert_eq!(unsafe { run_init(host.context(), start) }, 1);
        assert_eq!(unsafe { init(core::ptr::null()) }, 1);
        shutdown();
    }
}
