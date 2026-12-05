//! Portable package loader and runner.
//!
//! Platform hosts only implement [`Host`]; everything else (package parsing,
//! module verification, limits, capability grants, entry selection) lives here.

use crate::error::VmError;
use crate::format::{Module, ModuleError};
use crate::host::{CapabilitySet, Host};
use crate::interp::{Limits, Vm};
use crate::manifest::Manifest;
use crate::package::{Package, PackageError};
use alloc::string::{String, ToString};

#[derive(Debug)]
pub enum RuntimeError {
    Package(PackageError),
    Module(ModuleError),
    Vm(VmError),
    MissingEntryModule,
    UnsupportedRuntime(String),
    MemoryLimit { requested: u64, limit: u64 },
}

impl From<PackageError> for RuntimeError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}

impl From<ModuleError> for RuntimeError {
    fn from(error: ModuleError) -> Self {
        Self::Module(error)
    }
}

impl From<VmError> for RuntimeError {
    fn from(error: VmError) -> Self {
        Self::Vm(error)
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    pub limits: Limits,
    /// Override the entry export. The default is the package entry export.
    pub export: Option<String>,
    /// Launcher grants that apply only to this app session.
    pub session_grants: alloc::vec::Vec<String>,
}

pub struct LoadedPackage {
    pub manifest: Manifest,
    pub module: Module,
    pub export: String,
}

/// Parse a package, verify its entry module, and apply the manifest limits.
pub fn load(bytes: &[u8]) -> Result<LoadedPackage, RuntimeError> {
    let package = Package::parse(bytes)?;
    if package.manifest.runtime != "avm1" {
        return Err(RuntimeError::UnsupportedRuntime(
            package.manifest.runtime.clone(),
        ));
    }
    let entry = package
        .entry_module()
        .ok_or(RuntimeError::MissingEntryModule)?;
    let module = Module::parse(entry)?;
    let limit = package.manifest.maximum_memory.unwrap_or(16 * 1024 * 1024);
    let requested = module.memory_max_pages as u64 * 4096;
    if requested > limit {
        return Err(RuntimeError::MemoryLimit { requested, limit });
    }
    let export = package.entry_export_name().unwrap_or("main").to_string();
    Ok(LoadedPackage {
        manifest: package.manifest.clone(),
        module,
        export,
    })
}

/// Run a loaded package on a platform host.
pub fn run_loaded<H: Host>(
    loaded: LoadedPackage,
    host: &mut H,
    options: RunOptions,
) -> Result<i32, RuntimeError> {
    let mut capabilities =
        CapabilitySet::from_manifest_with_grants(&loaded.manifest, &options.session_grants);
    let mut vm = Vm::new(loaded.module, options.limits)?;
    let export = options.export.unwrap_or(loaded.export);
    Ok(vm.run(&export, &mut capabilities, host)?)
}

/// Load and run a package in one call.
pub fn run_package<H: Host>(
    bytes: &[u8],
    host: &mut H,
    options: RunOptions,
) -> Result<i32, RuntimeError> {
    run_loaded(load(bytes)?, host, options)
}
