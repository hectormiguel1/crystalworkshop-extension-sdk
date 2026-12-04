//! Steps of `menu_settings.feature`: every game refuses the SDK's own
//! Configuration-list settings rows (Crux's Mod Settings menu owns those
//! lists, fed by `settings!` providers).
use super::Sdk;
use crystalworkshop_ext_sdk::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::host::Host;
use crystalworkshop_ext_sdk::menu::{
    self, FIRST_SETTING_ID, KindError, LAST_SETTING_ID, MenuError, SETTING_GET, SETTING_SET,
    Setting, SettingEvent, SettingKind, TextError, is_setting_id, setting_capacity,
};
use crystalworkshop_ext_sdk::testing::{FakeGame, FakeHost};
use cucumber::{given, then, when};

fn get() -> i32 {
    0
}

fn set(_: i32) {}

fn toggle(label: &str) -> Setting<'_> {
    Setting {
        label,
        help: "Makes it loud.",
        kind: SettingKind::Toggle,
        get,
        set,
    }
}

fn live(host: &FakeHost) -> Host {
    unsafe { Host::from_raw(host.context()) }.unwrap()
}

#[given(expr = "a fake {word} game for settings rows")]
fn a_game(w: &mut Sdk, name: String) {
    w.game = None;
    let fake = Box::new(FakeGame::new(match name.as_str() {
        "XIII" => GAME_XIII,
        "XIII-2" => GAME_XIII_2,
        "LR" => GAME_LR,
        other => panic!("unknown game {other}"),
    }));
    w.host = Some(Box::new(fake.host()));
    w.game = Some(fake);
}

#[when("a unit adds a toggle setting")]
fn adds_toggle(w: &mut Sdk) {
    let host = live(w.host.as_deref().expect("a fake host"));
    w.menu_error = menu::add_setting(&host, &toggle("Loud mode")).err();
}

#[then(expr = "it is told to use a settings provider for game {int}")]
fn told_provider(w: &mut Sdk, game: u32) {
    let e = w.menu_error.expect("a refusal");
    assert_eq!(e, MenuError::SettingsProvider { game });
    assert!(
        e.to_string()
            .contains("register a settings! provider instead")
    );
    assert_eq!(w.game.as_deref().expect("a fake game").log().writes, 0);
}

#[then(expr = "the game takes no settings rows for game {int}")]
fn no_rows(_: &mut Sdk, game: u32) {
    assert_eq!(setting_capacity(game), None);
    assert_eq!(menu::remove_all(game), 0);
}

#[then("a setting for another game is refused as unsupported")]
fn unsupported(w: &mut Sdk) {
    w.game = None;
    assert_eq!(
        menu::add_setting(&live(&FakeHost::new(9)), &toggle("Ok")),
        Err(MenuError::UnsupportedGame(9))
    );
}

#[then("the retired settings row API keeps its types")]
fn retired_types(_: &mut Sdk) {
    assert!(is_setting_id(FIRST_SETTING_ID) && is_setting_id(LAST_SETTING_ID));
    assert!(!is_setting_id(FIRST_SETTING_ID - 1) && !is_setting_id(LAST_SETTING_ID + 1));
    assert_ne!(SETTING_GET, SETTING_SET);
    let event = SettingEvent {
        size: 0,
        op: SETTING_GET,
        id: 0,
        game: 0,
        value: 0,
        reserved: 0,
        get: 0,
        set: 0,
    };
    assert_eq!(event.op, SETTING_GET);
    let kinds = [
        SettingKind::Choice(&["a"]),
        SettingKind::Range {
            min: 0,
            max: 1,
            step: 1,
        },
    ];
    assert_ne!(kinds[0], kinds[1]);
    assert_eq!(
        KindError::ChoiceText(TextError::Empty).to_string(),
        "a choice text: the text is empty"
    );
    assert_eq!(
        KindError::Choices { count: 9 }.to_string(),
        "a choice needs 1..=8 texts, not 9"
    );
    assert_eq!(
        MenuError::Kind(KindError::Range).to_string(),
        "a range needs min <= max and step >= 1"
    );
}
