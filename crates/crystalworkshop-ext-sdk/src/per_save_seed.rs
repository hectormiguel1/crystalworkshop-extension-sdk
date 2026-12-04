use super::{Body, Inner, Key, Mode, NEW_GAME_PROFILE, PerSave, SaveEvent, status};
use std::sync::MutexGuard;

pub(super) fn finish_open(store: &PerSave, mut inner: MutexGuard<'_, Inner>) {
    let body: Option<Body> = if inner.mode == Mode::Ready && store.adapter.accepts_new_game_seed() {
        let key = Key {
            profile: NEW_GAME_PROFILE,
            slot: 0,
        };
        store.read_locked(&inner, &key)
    } else {
        None
    };
    inner.new_game_seed = body.clone();
    drop(inner);
    if let Some(body) = body.as_ref() {
        store.adapter.restore(Some(body));
    }
}

pub(super) fn new_game(store: &PerSave) -> i32 {
    let mut inner = store.lock();
    if let Some(body) = inner.new_game_seed.clone() {
        inner.active = None;
        drop(inner);
        store.adapter.restore(Some(&body));
        return status::OK;
    }
    drop(inner);

    store.adapter.new_game();
    let mut inner = store.lock();
    inner.active = None;
    store.say(
        &inner,
        crate::abi::level::INFO,
        "new game: settings kept from the title screen",
    );
    status::OK
}

pub(super) fn reserved_for(store: &PerSave, key: &Key) -> bool {
    key.profile == NEW_GAME_PROFILE && store.adapter.accepts_new_game_seed()
}

pub(super) fn real_key(store: &PerSave, event: &SaveEvent, slots: u32) -> Option<Key> {
    Key::of(event, slots).filter(|key| !reserved_for(store, key))
}
