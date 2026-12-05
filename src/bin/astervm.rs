//! Command-line runner for Aster packages.

use aster_avm::runtime::{RunOptions, RuntimeError};
use aster_avm::stdhost::DesktopHost;
use std::path::PathBuf;

fn main() {
    if let Err(message) = run() {
        eprintln!("astervm: {message}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "run".to_string());
    if command != "run" {
        return Err(usage());
    }
    let package_path = args.next().ok_or_else(usage)?;
    let mut data_root = std::env::current_dir()
        .map_err(|error| error.to_string())?
        .join(".astervm");
    let mut export = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--data" => {
                data_root = PathBuf::from(args.next().ok_or_else(usage)?);
            }
            "--export" => {
                export = Some(args.next().ok_or_else(usage)?);
            }
            other => return Err(format!("unknown option '{other}'\n{}", usage())),
        }
    }
    let bytes = std::fs::read(&package_path)
        .map_err(|error| format!("cannot read {package_path}: {error}"))?;
    let loaded = aster_avm::runtime::load(&bytes).map_err(format_runtime)?;
    let mut host = DesktopHost::new(data_root);
    let options = RunOptions {
        export,
        ..RunOptions::default()
    };
    match aster_avm::runtime::run_loaded(loaded, &mut host, options) {
        Ok(code) => {
            println!("{code}");
            Ok(())
        }
        Err(error) => Err(format_runtime(error)),
    }
}

fn format_runtime(error: RuntimeError) -> String {
    format!("{error:?}")
}

fn usage() -> String {
    "usage: astervm run <package.avmpkg> [--data <dir>] [--export <name>]".to_string()
}
