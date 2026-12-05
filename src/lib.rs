#![cfg_attr(not(any(test, feature = "std")), no_std)]
#![forbid(unsafe_code)]

//! Aster Virtual Machine.
//!
//! AVM is the only execution environment for applications. This crate owns the
//! bytecode verifier, interpreter, host ABI, manifest/package format, and the
//! consent policy that keeps prompts from becoming harassment.

extern crate alloc;

#[cfg(any(test, feature = "assembler"))]
pub mod asm;
pub mod consent;
pub mod error;
#[cfg(feature = "fixtures")]
pub mod fixtures;
pub mod format;
pub mod heap;
pub mod host;
pub mod interp;
pub mod isa;
pub mod manifest;
pub mod memory;
pub mod package;
pub mod runtime;
#[cfg(feature = "std")]
pub mod stdhost;
pub mod value;

pub use error::{HostError, TrapCode, VmError};
pub use format::Module;
pub use heap::{Heap, Object};
pub use host::{
    CapabilitySet, ConsentDecision, ConsentRequest, Host, HostContext, HostOp, HostResult, HostSpec,
};
pub use interp::{Limits, Vm};
pub use manifest::{Manifest, PermissionRequest};
pub use package::Package;
pub use runtime::{LoadedPackage, RunOptions, RuntimeError, load, run_loaded, run_package};
pub use value::Value;

#[cfg(test)]
mod tests;
