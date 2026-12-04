//! Host utility: print the settings manifests in built unit DLLs' `.cwset`
//! sections (`#[derive(Settings)]`).
//!
//! `cargo run -p crystalworkshop-ext-sdk --example manifest_dump -- a.dll [b.dll ...]`
//!
//! `--raw OUT a.dll` also writes the DLL's `.cwset` section bytes (cut to
//! the section's virtual size) to `OUT`, to compare two builds byte for byte.
use crystalworkshop_ext_sdk::{manifest, pe};
use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut paths: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut raw = None;
    if paths.first().is_some_and(|a| a == "--raw") {
        if paths.len() != 3 {
            eprintln!("usage: manifest_dump --raw OUT UNIT.dll");
            return ExitCode::FAILURE;
        }
        raw = Some(paths.remove(1));
        paths.remove(0);
    }
    if paths.is_empty() {
        eprintln!("usage: manifest_dump UNIT.dll [UNIT.dll ...]");
        return ExitCode::FAILURE;
    }
    let mut ok = true;
    for path in paths {
        let shown = path.to_string_lossy().into_owned();
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("manifest_dump: {shown}: {e}");
                ok = false;
                continue;
            }
        };
        let section = pe::section(&bytes, manifest::SECTION);
        if let (Some(out), Ok(Some(section))) = (&raw, &section) {
            match std::fs::write(out, section) {
                Ok(()) => println!(
                    "manifest_dump: {shown}: wrote {} bytes to {}",
                    section.len(),
                    out.to_string_lossy()
                ),
                Err(e) => {
                    eprintln!("manifest_dump: {}: {e}", out.to_string_lossy());
                    ok = false;
                }
            }
        }
        match section {
            Err(e) => {
                eprintln!("manifest_dump: {shown}: {e:?}");
                ok = false;
            }
            Ok(None) => println!("manifest_dump: {shown}: no {} section", manifest::SECTION),
            Ok(Some(section)) => match manifest::parse_all(section) {
                Err(e) => {
                    eprintln!("manifest_dump: {shown}: {e}");
                    ok = false;
                }
                Ok(list) => {
                    for m in list {
                        println!(
                            "manifest_dump: {shown}: {} unit {} game {}: {} record(s), {} row(s)",
                            m.settings_id,
                            m.unit,
                            m.game,
                            m.records.len(),
                            m.nodes.len()
                        );
                        for (i, r) in m.records.iter().enumerate() {
                            let keys: Vec<&str> = r.fields.iter().map(|f| f.key.as_str()).collect();
                            let region = match r.global {
                                Some(g) => format!("{} (global, schema {})", r.unit, g.schema),
                                None => format!("{}.per_save", r.unit),
                            };
                            println!(
                                "  record {i}: {region} v{} hash {:#010x} flag role {} fields {}",
                                r.version,
                                r.layout_hash,
                                r.flag_role,
                                keys.join(",")
                            );
                        }
                        for (i, n) in m.nodes.iter().enumerate() {
                            println!(
                                "  {}{i} {} kind {} label {}",
                                "  ".repeat(m.depth(i) - 1),
                                n.field,
                                n.kind,
                                n.label
                            );
                        }
                    }
                }
            },
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
