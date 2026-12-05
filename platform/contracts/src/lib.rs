#![cfg_attr(not(test), no_std)]

//! Contract between AsterVM and an operating system.
//!
//! The VM owns the bytecode, capabilities, and permission checks. An OS owns the
//! actual services. Every platform implements [`Platform`]; the VM sees the
//! resulting object through [`ContractHost`], which supplies the application
//! manifest on every call.
//!
//! Aster uses the manifest for its own policy. Other platforms may ignore it.
//! Capability checks still happen in the VM before the platform is reached.

extern crate alloc;

use aster_avm::error::HostError;
use aster_avm::host::{ConsentDecision, ConsentRequest, Host, HostContext, HostSpec};
use aster_avm::manifest::Manifest;
use aster_avm::value::Value;

/// Application metadata supplied to every platform operation.
#[derive(Clone, Copy)]
pub struct AppContext<'a> {
    pub manifest: &'a Manifest,
}

impl<'a> AppContext<'a> {
    pub fn new(manifest: &'a Manifest) -> Self {
        Self { manifest }
    }

    pub fn id(&self) -> &'a str {
        &self.manifest.id
    }

    pub fn name(&self) -> &'a str {
        &self.manifest.name
    }

    pub fn publisher(&self) -> &'a str {
        &self.manifest.publisher
    }

    pub fn has_permission(&self, kind: &str) -> bool {
        self.manifest
            .permissions
            .iter()
            .any(|permission| permission.kind == kind)
    }
}

/// The operating-system surface required by AsterVM.
///
/// A platform decides how to implement each standard operation. Unsupported
/// operations return [`HostError::UNAVAILABLE`].
pub trait Platform {
    fn call(
        &mut self,
        app: &AppContext<'_>,
        spec: HostSpec,
        args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError>;

    /// Ask the user for a declared but not-yet-granted permission.
    ///
    /// The default is deny: a platform that cannot present a trusted prompt must
    /// not grant the capability.
    fn authorize(&mut self, app: &AppContext<'_>, request: &ConsentRequest) -> ConsentDecision {
        let _ = (app, request);
        ConsentDecision::Deny
    }

    /// Values the platform retains outside the VM register file.
    fn gc_roots(&self) -> &[Value] {
        &[]
    }
}

/// Adapts a [`Platform`] to the VM host interface and injects the manifest.
pub struct ContractHost<'a, P: Platform> {
    platform: &'a mut P,
    manifest: &'a Manifest,
}

impl<'a, P: Platform> ContractHost<'a, P> {
    pub fn new(platform: &'a mut P, manifest: &'a Manifest) -> Self {
        Self { platform, manifest }
    }
}

impl<P: Platform> Host for ContractHost<'_, P> {
    fn call(
        &mut self,
        spec: HostSpec,
        args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError> {
        let app = AppContext::new(self.manifest);
        self.platform.call(&app, spec, args, ctx)
    }

    fn authorize(&mut self, request: &ConsentRequest) -> ConsentDecision {
        let app = AppContext::new(self.manifest);
        self.platform.authorize(&app, request)
    }

    fn gc_roots(&self) -> &[Value] {
        self.platform.gc_roots()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    struct Fake {
        seen: Option<String>,
    }

    impl Platform for Fake {
        fn call(
            &mut self,
            _app: &AppContext<'_>,
            _spec: HostSpec,
            _args: &[Value],
            _ctx: &mut HostContext<'_>,
        ) -> Result<Value, HostError> {
            Ok(Value::Unit)
        }

        fn authorize(
            &mut self,
            app: &AppContext<'_>,
            _request: &ConsentRequest,
        ) -> ConsentDecision {
            self.seen = Some(app.id().to_string());
            ConsentDecision::Allow
        }
    }

    #[test]
    fn contract_host_passes_the_manifest() {
        let manifest = Manifest {
            manifest_version: 1,
            id: "com.example.app".to_string(),
            name: "App".to_string(),
            version: "1.0.0".to_string(),
            publisher: "Test".to_string(),
            publisher_key: None,
            entry: "app.main".to_string(),
            runtime: "avm1".to_string(),
            min_os: "0.1".to_string(),
            description: None,
            homepage: None,
            license: None,
            icon: None,
            background: false,
            minimum_memory: None,
            maximum_memory: None,
            permissions: Vec::new(),
        };
        let request = ConsentRequest {
            app_id: "com.example.app".to_string(),
            app_name: "App".to_string(),
            publisher: "Test".to_string(),
            permission: "files.read".to_string(),
            reason: "test".to_string(),
            resource: "app://data/a".to_string(),
            consequence: "test".to_string(),
        };
        let mut platform = Fake { seen: None };
        {
            let mut host = ContractHost::new(&mut platform, &manifest);
            assert_eq!(host.authorize(&request), ConsentDecision::Allow);
        }
        assert_eq!(platform.seen.as_deref(), Some("com.example.app"));
    }
}
