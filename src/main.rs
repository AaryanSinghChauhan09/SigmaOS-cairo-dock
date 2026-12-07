//! cairo-dock — SigmaOS dock configuration tool.
//!
//! Usage:
//!   cairo-dock list [file]              Show dock config summary
//!   cairo-dock show [file]              Dump config as JSON
//!   cairo-dock launchers [file]         List pinned launchers
//!   cairo-dock pin <entry> [file]       Pin a launcher (desktop id/path)
//!   cairo-dock unpin <entry> [file]     Remove a pinned launcher
//!   cairo-dock move <from> <to> [file]  Reorder launchers (0-based)
//!   cairo-dock set <key> <val> [file]   Set position/icon-size/autohide/
//!                                       theme/show-dock/magnification
//!   cairo-dock default-paths            Show config search paths

use sigmaos_cairo_dock::dock::{self, DockConfig, Position};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

fn resolve_path(args: &[String], idx: usize) -> PathBuf {
    if let Some(p) = args.get(idx) {
        return PathBuf::from(p);
    }
    DockConfig::default_paths()
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| {
            std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config/cairo-dock/dock.json"))
                .unwrap_or_else(|_| PathBuf::from("dock.json"))
        })
}

fn load(path: &std::path::Path) -> Result<DockConfig, dock::DockError> {
    DockConfig::load(path)
}

fn save(path: &std::path::Path, cfg: &DockConfig) -> Result<(), dock::DockError> {
    let json = cfg.to_json()?;
    std::fs::write(path, json)?;
    Ok(())
}

fn emit(s: &str) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cairo-dock: write failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ! {
    eprintln!("usage: cairo-dock list|show|launchers|pin|unpin|move|set|default-paths [args]");
    std::process::exit(2);
}

fn fail(e: impl std::fmt::Display) -> ExitCode {
    eprintln!("cairo-dock: {e}");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };

    match cmd.as_str() {
        "default-paths" => {
            let mut s = String::new();
            for p in DockConfig::default_paths() {
                s.push_str(&format!("{}\n", p.display()));
            }
            emit(&s)
        }
        "list" => {
            let path = resolve_path(&args, 1);
            match load(&path) {
                Ok(cfg) => emit(&format!(
                    "position={} icon-size={} autohide={} theme={} launchers={} show-dock={}\nfile: {}\n",
                    cfg.position,
                    cfg.icon_size,
                    cfg.autohide,
                    cfg.theme,
                    cfg.launchers.len(),
                    cfg.show_dock,
                    path.display()
                )),
                Err(e) => fail(e),
            }
        }
        "show" => {
            let path = resolve_path(&args, 1);
            match load(&path).and_then(|c| c.to_json()) {
                Ok(j) => emit(&format!("{j}\n")),
                Err(e) => fail(e),
            }
        }
        "launchers" => {
            let path = resolve_path(&args, 1);
            match load(&path) {
                Ok(cfg) => {
                    let mut s = String::new();
                    for (i, l) in cfg.launchers.iter().enumerate() {
                        let resolved = cfg.resolve_launcher(l);
                        s.push_str(&format!(
                            "{i}\t{l}{}\n",
                            resolved
                                .map(|p| format!("\t{}", p.display()))
                                .unwrap_or_default()
                        ));
                    }
                    emit(&s)
                }
                Err(e) => fail(e),
            }
        }
        "pin" | "unpin" => {
            let Some(entry) = args.get(1) else { usage() };
            let path = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| resolve_path(&args, usize::MAX));
            match load(&path) {
                Ok(mut cfg) => {
                    let changed = if cmd == "pin" {
                        cfg.pin(entry)
                    } else {
                        cfg.unpin(entry)
                    };
                    if !changed {
                        return fail(format!(
                            "launcher '{entry}' {}",
                            if cmd == "pin" {
                                "already pinned"
                            } else {
                                "not pinned"
                            }
                        ));
                    }
                    match save(&path, &cfg) {
                        Ok(()) => {
                            println!("{cmd} {entry}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                }
                Err(e) => fail(e),
            }
        }
        "move" => {
            let (Some(from), Some(to)) = (args.get(1), args.get(2)) else {
                usage()
            };
            let path = resolve_path(&args, 3);
            let (Ok(from), Ok(to)) = (from.parse::<usize>(), to.parse::<usize>()) else {
                return fail("move requires numeric from/to indices");
            };
            match load(&path) {
                Ok(mut cfg) => {
                    if !cfg.reorder(from, to) {
                        return fail("index out of range");
                    }
                    match save(&path, &cfg) {
                        Ok(()) => {
                            println!("moved {from} -> {to}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                }
                Err(e) => fail(e),
            }
        }
        "set" => {
            let (Some(key), Some(val)) = (args.get(1), args.get(2)) else {
                usage()
            };
            let path = resolve_path(&args, 3);
            match load(&path) {
                Ok(mut cfg) => {
                    let r: Result<(), dock::DockError> = (|| {
                        match key.as_str() {
                            "position" => cfg.position = Position::parse(val)?,
                            "icon-size" => {
                                cfg.icon_size = val.parse().map_err(|_| {
                                    dock::DockError::BadPosition(format!("icon-size '{val}'"))
                                })?
                            }
                            "autohide" => {
                                cfg.autohide = val.parse().map_err(|_| {
                                    dock::DockError::BadPosition(format!("autohide '{val}'"))
                                })?
                            }
                            "show-dock" => {
                                cfg.show_dock = val.parse().map_err(|_| {
                                    dock::DockError::BadPosition(format!("show-dock '{val}'"))
                                })?
                            }
                            "magnification" => {
                                cfg.magnification = val.parse().map_err(|_| {
                                    dock::DockError::BadPosition(format!("magnification '{val}'"))
                                })?
                            }
                            "theme" => cfg.theme = val.clone(),
                            other => {
                                cfg.extra.insert(
                                    other.to_string(),
                                    serde_json::Value::String(val.clone()),
                                );
                            }
                        }
                        Ok(())
                    })();
                    match r.and_then(|_| save(&path, &cfg)) {
                        Ok(()) => {
                            println!("{key} = {val}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                }
                Err(e) => fail(e),
            }
        }
        _ => usage(),
    }
}
