//! The live hooks in a relocated synthetic image (i686 Windows / Wine):
//! the image is allocated wherever the system puts it (never the
//! executables' preferred base), holds every profiled byte, and its called
//! functions are entry detours (`jmp rel32`) to fakes recording each call.
use super::super::profiles::{self, Profile};
use super::super::{Entry, FIRST_ID, MenuError, Selected, add_main_entry};
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crate::host::Host;
use crate::testing::FakeHost;
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::ffi::CStr;
use std::sync::Mutex;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualAlloc(at: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
}

static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The current game's list offsets: count, cursor, ids, flags.
static LIST: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

fn record(line: String) {
    CALLS.lock().unwrap().push(line);
}

fn take() -> Vec<String> {
    core::mem::take(&mut *CALLS.lock().unwrap())
}

fn text(p: *const u8) -> String {
    unsafe { CStr::from_ptr(p.cast()) }
        .to_string_lossy()
        .into_owned()
}

unsafe fn put(at: usize, value: u32) {
    unsafe { (at as *mut u32).write_unaligned(value) };
}

unsafe fn get(at: usize) -> u32 {
    unsafe { (at as *const u32).read_unaligned() }
}

fn off(i: usize) -> usize {
    LIST[i].load(Ordering::Relaxed)
}

unsafe extern "thiscall" fn set_cursor(list: usize, index: i32) {
    record(format!("cursor {index}"));
    unsafe { put(list + off(1), index as u32) };
}

unsafe extern "thiscall" fn add_item(list: usize, label: *const u8, id: u32) {
    record(format!("add {} {id:#x}", text(label)));
    unsafe {
        let n = get(list + off(0)) as usize;
        put(list + off(2) + n * 4, id);
        put(list + off(3) + n * 4, 0);
        put(list + off(0), n as u32 + 1);
    }
}

unsafe extern "thiscall" fn retail_decide(_: usize) {
    record("retail decide".into());
}

unsafe extern "thiscall" fn retail_help(_: usize) {
    record("retail help".into());
}

unsafe extern "thiscall" fn help_text(manager: usize, help: *const u8) {
    assert_eq!(manager, &MANAGER as *const u32 as usize);
    record(format!("help {}", text(help)));
}

unsafe extern "thiscall" fn help_flags(manager: usize, help: *const u8, a: u32, b: u32) {
    assert_eq!(manager, &MANAGER as *const u32 as usize);
    record(format!("help {} {a} {b}", text(help)));
}

unsafe extern "thiscall" fn show_on_menu(_: usize, message: *const u8) {
    record(format!("message {}", text(message)));
}

unsafe extern "C" fn show_text(message: *const u8) {
    record(format!("message {}", text(message)));
}

unsafe extern "thiscall" fn open_window(window: usize, a: u32, b: u32) {
    assert_eq!(window, &raw const WINDOW as usize);
    record(format!("open {a} {b}"));
}

static MANAGER: u32 = 0;
/// A window object: its vtable pointer (set at run time).
static mut WINDOW: [usize; 1] = [0];
static mut VTABLE: [usize; 0x200 / 4] = [0; 0x200 / 4];

unsafe extern "C" fn create_notice(message: *const u8) -> usize {
    record(format!("message {}", text(message)));
    &raw const WINDOW as usize
}

fn jmp(from: usize, to: usize) -> [u8; 5] {
    let rel = (to as u32).wrapping_sub(from as u32 + 5).to_le_bytes();
    [0xe9, rel[0], rel[1], rel[2], rel[3]]
}

/// A synthetic image of `p` at a system-chosen (relocated) address.
fn image(p: &Profile) -> (usize, usize) {
    let mut end = p.help_manager + 4;
    for s in p.sites {
        end = end.max(s.rva + s.bytes.len() as u32);
    }
    end = end
        .max(p.help.rva + 4)
        .max(p.append.rva + 5)
        .max(p.decide.rva + 5);
    let size = (end as usize + 0xfff) & !0xfff;
    let base = unsafe { VirtualAlloc(core::ptr::null_mut(), size, 0x3000, 0x40) } as usize;
    assert_ne!(base, 0);
    assert_ne!(base, 0x40_0000, "the image must be relocated");
    let w = |rva: u32, bytes: &[u8]| unsafe {
        core::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            (base + rva as usize) as *mut u8,
            bytes.len(),
        )
    };
    for s in p.sites {
        w(s.rva, s.bytes);
    }
    for ptr in p.pointers {
        w(ptr.rva, ptr.prefix);
        w(
            ptr.rva + ptr.prefix.len() as u32,
            &((base as u32) + ptr.target).to_le_bytes(),
        );
    }
    w(p.append.rva, &p.append.retail());
    w(p.decide.rva, &p.decide.retail());
    w(p.help.rva, &((base as u32) + p.help.target).to_le_bytes());
    w(
        p.help_manager,
        &(&MANAGER as *const u32 as u32).to_le_bytes(),
    );
    let message: usize = match p.message_abi {
        profiles::MessageAbi::Menu => {
            show_on_menu as unsafe extern "thiscall" fn(usize, *const u8) as usize
        }
        profiles::MessageAbi::Text => show_text as unsafe extern "C" fn(*const u8) as usize,
        profiles::MessageAbi::CreateThenOpen { open } => {
            unsafe {
                VTABLE[open as usize / 4] =
                    open_window as unsafe extern "thiscall" fn(usize, u32, u32) as usize;
                WINDOW[0] = &raw const VTABLE as usize;
            }
            create_notice as unsafe extern "C" fn(*const u8) -> usize as usize
        }
    };
    let set_help = match p.help_abi {
        profiles::HelpAbi::Text => {
            help_text as unsafe extern "thiscall" fn(usize, *const u8) as usize
        }
        profiles::HelpAbi::TextAndFlags => {
            help_flags as unsafe extern "thiscall" fn(usize, *const u8, u32, u32) as usize
        }
    };
    for (rva, to) in [
        (
            p.append.target,
            set_cursor as unsafe extern "thiscall" fn(usize, i32) as usize,
        ),
        (
            p.add_item,
            add_item as unsafe extern "thiscall" fn(usize, *const u8, u32) as usize,
        ),
        (
            p.decide.target,
            retail_decide as unsafe extern "thiscall" fn(usize) as usize,
        ),
        (
            p.help.target,
            retail_help as unsafe extern "thiscall" fn(usize) as usize,
        ),
        (p.set_help, set_help),
        (p.message, message),
    ] {
        w(rva, &jmp(base + rva as usize, to));
    }
    (base, size)
}

fn native_hello(s: &Selected) {
    s.show_message("Native hello").unwrap();
    s.set_help("Said hello.").unwrap();
}

unsafe fn call_site(base: usize, rva: u32) -> usize {
    let at = base + rva as usize;
    let rel = unsafe { get(at + 1) };
    (at as u32 + 5).wrapping_add(rel) as usize
}

fn run(game: u32, retail: usize) {
    let p = profiles::for_game(game).unwrap();
    let l = p.layout;
    for (i, v) in [l.count, l.cursor, l.ids, l.flags].into_iter().enumerate() {
        LIST[i].store(v as usize, Ordering::Relaxed);
    }
    let (base, size) = image(p);
    let mut fake = FakeHost::new(game);
    fake.context_mut().game_base = base;
    fake.context_mut().game_size = size;
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    let entry = Entry {
        label: "Hello",
        help: "Native help.",
        on_select: native_hello,
    };
    let id = add_main_entry(&host, &entry).unwrap();
    assert_eq!(id.value(), FIRST_ID);
    // The same unit again: the owner's patches are accepted.
    let second = add_main_entry(
        &host,
        &Entry {
            label: "$second",
            ..entry
        },
    )
    .unwrap();
    assert_eq!(second.value(), FIRST_ID + 1);
    if p.entries() == 2 {
        let third = add_main_entry(
            &host,
            &Entry {
                label: "Third",
                ..entry
            },
        );
        assert_eq!(third, Err(MenuError::Full { capacity: 2 }));
    }

    let menu = Box::leak(Box::new([0u8; 0x800])).as_mut_ptr() as usize;
    let commands = Box::leak(Box::new([0u8; 0x800])).as_mut_ptr() as usize;
    let options = Box::leak(Box::new([0u8; 0x800])).as_mut_ptr() as usize;
    let substate = Box::leak(Box::new([0u8; 0x800])).as_mut_ptr() as usize;
    unsafe {
        put(menu + l.command_list as usize, commands as u32);
        put(menu + l.active_list as usize, commands as u32);
        if let Some(o) = l.option_list {
            put(menu + o as usize, options as u32);
        }
        if let Some((object, field)) = l.help_substate {
            put(menu + object as usize, substate as u32);
            put(substate + field as usize, u32::MAX);
        }
        if let Some((at, open)) = l.decide_gate {
            *((menu + at as usize) as *mut u8) = open;
        }
        for i in 0..retail {
            put(commands + l.ids as usize + i * 4, i as u32);
        }
        put(commands + l.count as usize, retail as u32);
    }
    take();
    unsafe {
        let append: unsafe extern "thiscall" fn(usize, i32) =
            core::mem::transmute(call_site(base, p.append.rva));
        append(commands, 0);
    }
    let want = ["add Hello 0x1000", "add $second 0x1001", "cursor 0"];
    assert_eq!(take(), want, "{}", p.title);

    let help: unsafe extern "thiscall" fn(usize) =
        unsafe { core::mem::transmute(get(base + p.help.rva as usize) as usize) };
    let decide: unsafe extern "thiscall" fn(usize) =
        unsafe { core::mem::transmute(call_site(base, p.decide.rva)) };
    let line = |t: &str| match p.help_abi {
        profiles::HelpAbi::Text => format!("help {t}"),
        profiles::HelpAbi::TextAndFlags => format!("help {t} 0 0"),
    };
    let shown = |t: &str| {
        let mut v = Vec::new();
        if p.help_clear_first {
            v.push(line(""));
        }
        v.push(line(t));
        v
    };
    unsafe {
        put(commands + l.cursor as usize, retail as u32);
        help(menu);
        assert_eq!(take(), shown("Native help."));
        decide(menu);
        let mut want = vec!["message Native hello".to_owned()];
        if matches!(p.message_abi, profiles::MessageAbi::CreateThenOpen { .. }) {
            want.push("open 0 1".into());
        }
        want.extend(shown("Said hello."));
        assert_eq!(take(), want, "a mod row never reaches the game's decide");
        put(commands + l.cursor as usize, 0);
        help(menu);
        decide(menu);
        assert_eq!(take(), ["retail help", "retail decide"]);
    }
}

#[test]
fn the_live_hooks_route_mod_rows_in_a_relocated_image() {
    run(GAME_XIII, 10);
    run(GAME_XIII_2, 14);
    run(GAME_LR, 10);
}
