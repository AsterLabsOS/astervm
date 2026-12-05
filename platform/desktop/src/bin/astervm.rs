//! Command-line runner for Aster packages.

use aster_avm::host::CapabilitySet;
use aster_avm::interp::Vm;
use aster_avm::runtime::{RunOptions, RuntimeError, load};
use aster_platform_contract::ContractHost;
use aster_platform_desktop::DesktopHost;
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
    let mut options = RunOptions::default();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--data" => {
                data_root = PathBuf::from(args.next().ok_or_else(usage)?);
            }
            "--export" => {
                options.export = Some(args.next().ok_or_else(usage)?);
            }
            other => return Err(format!("unknown option '{other}'\n{}", usage())),
        }
    }
    let bytes = std::fs::read(&package_path)
        .map_err(|error| format!("cannot read {package_path}: {error}"))?;
    let loaded = load(&bytes).map_err(format_runtime)?;
    let mut capabilities =
        CapabilitySet::from_manifest_with_grants(&loaded.manifest, &options.session_grants);
    let export = options.export.unwrap_or(loaded.export);
    let mut vm = Vm::new(loaded.module, options.limits).map_err(|error| format!("{error:?}"))?;
    let mut host = DesktopHost::new(data_root);
    let mut platform = ContractHost::new(&mut host, &loaded.manifest);
    match vm.run(&export, &mut capabilities, &mut platform) {
        Ok(code) => {
            println!("{code}");
            Ok(())
        }
        Err(error) => Err(format!("{error:?}")),
    }
}

fn format_runtime(error: RuntimeError) -> String {
    format!("{error:?}")
}

fn usage() -> String {
    "usage: astervm run <package.avmpkg> [--data <dir>] [--export <name>]".to_string()
}
