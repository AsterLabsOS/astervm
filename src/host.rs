//! Host ABI: the complete authority surface of an app.
//!
//! A module may only import interfaces listed here. Each capability import is
//! bound to one permission kind; the runtime checks that permission before the
//! host is called.

use crate::error::HostError;
use crate::heap::Heap;
use crate::manifest::{Manifest, PermissionRequest};
use crate::memory::LinearMemory;
use crate::value::Value;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const PERMISSION_UI_WINDOW: &str = "ui.window";
pub const PERMISSION_LOG_WRITE: &str = "log.write";
pub const PERMISSION_CLOCK_COARSE: &str = "clock.coarse";
pub const PERMISSION_NOTIFICATIONS_POST: &str = "notifications.post";
pub const PERMISSION_NETWORK_REQUEST: &str = "network.request";
pub const PERMISSION_FILES_READ: &str = "files.read";
pub const PERMISSION_FILES_WRITE: &str = "files.write";
pub const PERMISSION_FILES_CREATE: &str = "files.create";
pub const PERMISSION_FILES_DELETE: &str = "files.delete";
pub const PERMISSION_CLIPBOARD_READ: &str = "clipboard.read";
pub const PERMISSION_CLIPBOARD_WRITE: &str = "clipboard.write";
pub const PERMISSION_LOCATION_READ: &str = "location.read";
pub const PERMISSION_CAMERA_CAPTURE: &str = "camera.capture";
pub const PERMISSION_SCREEN_CAPTURE: &str = "screen.capture";
pub const PERMISSION_PROCESS_ENV: &str = "process.env";

/// The largest app file the v0.1 host will read or write. The manifest may
/// tighten this later; the VM and host enforce it independently of the app.
pub const MAX_APP_FILE_BYTES: usize = 1024 * 1024;

/// Baseline permissions are issued at launch, but only when the manifest
/// declares them. They are still revocable and still checked on every call.
pub const BASELINE_PERMISSIONS: &[&str] = &[
    PERMISSION_UI_WINDOW,
    PERMISSION_LOG_WRITE,
    PERMISSION_CLOCK_COARSE,
];

/// Permissions accepted by the v1 manifest parser. This is intentionally a
/// closed set: a manifest cannot invent an authority category.
pub const PERMISSION_CATALOG: &[&str] = &[
    PERMISSION_UI_WINDOW,
    PERMISSION_LOG_WRITE,
    PERMISSION_CLOCK_COARSE,
    "files.read",
    "files.write",
    "files.create",
    "files.delete",
    PERMISSION_NETWORK_REQUEST,
    "camera.capture",
    "microphone.capture",
    "location.read",
    "screen.capture",
    "clipboard.read",
    "clipboard.write",
    PERMISSION_NOTIFICATIONS_POST,
    "contacts.read",
    "calendar.read",
    "photos.read",
    "usb.access",
    "bluetooth.access",
    "printing.print",
    "input.monitor",
    "automation.control",
    "accessibility.control",
    PERMISSION_PROCESS_ENV,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostResult {
    Unit,
    I32,
    I64,
    Bool,
    String,
    AnyRef,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostSpec {
    pub op: HostOp,
    pub permission: Option<&'static str>,
    pub params: usize,
    pub result: HostResult,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostOp {
    LogWrite,
    UiWidth,
    UiHeight,
    UiClear,
    UiFillRect,
    UiFillRoundRect,
    UiText,
    UiPresent,
    NotifyPost,
    NetRequest,
    NetGet,
    NetPost,
    ClockCoarseMs,
    ClockMonotonicMs,
    FsReadText,
    FsWriteText,
    FsExists,
    FsDelete,
    FsList,
    FsSize,
    FsCreateDir,
    ClipboardReadText,
    ClipboardWriteText,
    LocationGet,
    CameraCapture,
    ScreenCapture,
    OsPlatform,
    OsArch,
    OsHostname,
    OsHomedir,
    OsTmpdir,
    OsUptime,
    OsTotalMemory,
    OsFreeMemory,
    OsCpus,
    OsUserInfo,
    PathJoin,
    PathBasename,
    PathDirname,
    PathExtname,
    PathNormalize,
    PathIsAbsolute,
    PathSep,
    ProcessArgv,
    ProcessEnvGet,
    ProcessEnvSet,
    ProcessCwd,
    ProcessChdir,
    ProcessPid,
    RandomBytes,
    RandomNumber,
    FsIsFile,
    FsIsDir,
    FsRename,
    FsCopy,
    FsAppendText,
    NetFetch,
}

/// Resolve an import name to its one and only host operation.
pub fn resolve(interface: &str, method: &str) -> Option<HostSpec> {
    let (op, permission, params, result) = match (interface, method) {
        ("aster.log", "write") => (
            HostOp::LogWrite,
            Some(PERMISSION_LOG_WRITE),
            1,
            HostResult::Unit,
        ),
        ("aster.ui", "width") => (
            HostOp::UiWidth,
            Some(PERMISSION_UI_WINDOW),
            0,
            HostResult::I32,
        ),
        ("aster.ui", "height") => (
            HostOp::UiHeight,
            Some(PERMISSION_UI_WINDOW),
            0,
            HostResult::I32,
        ),
        ("aster.ui", "clear") => (
            HostOp::UiClear,
            Some(PERMISSION_UI_WINDOW),
            1,
            HostResult::Unit,
        ),
        ("aster.ui", "fill_rect") => (
            HostOp::UiFillRect,
            Some(PERMISSION_UI_WINDOW),
            5,
            HostResult::Unit,
        ),
        ("aster.ui", "fill_round_rect") => (
            HostOp::UiFillRoundRect,
            Some(PERMISSION_UI_WINDOW),
            6,
            HostResult::Unit,
        ),
        ("aster.ui", "text") => (
            HostOp::UiText,
            Some(PERMISSION_UI_WINDOW),
            5,
            HostResult::Unit,
        ),
        ("aster.ui", "present") => (
            HostOp::UiPresent,
            Some(PERMISSION_UI_WINDOW),
            0,
            HostResult::Unit,
        ),
        ("aster.notify", "post") => (
            HostOp::NotifyPost,
            Some(PERMISSION_NOTIFICATIONS_POST),
            2,
            HostResult::Unit,
        ),
        ("aster.net", "request") => (
            HostOp::NetRequest,
            Some(PERMISSION_NETWORK_REQUEST),
            1,
            HostResult::I32,
        ),
        ("aster.net", "get") => (
            HostOp::NetGet,
            Some(PERMISSION_NETWORK_REQUEST),
            1,
            HostResult::String,
        ),
        ("aster.net", "post") => (
            HostOp::NetPost,
            Some(PERMISSION_NETWORK_REQUEST),
            2,
            HostResult::String,
        ),
        ("aster.clock", "coarse_ms") => (
            HostOp::ClockCoarseMs,
            Some(PERMISSION_CLOCK_COARSE),
            0,
            HostResult::I64,
        ),
        ("aster.clock", "monotonic_ms") => (
            HostOp::ClockMonotonicMs,
            Some(PERMISSION_CLOCK_COARSE),
            0,
            HostResult::I64,
        ),
        ("aster.fs", "read_text") => (
            HostOp::FsReadText,
            Some("files.read"),
            1,
            HostResult::String,
        ),
        ("aster.fs", "write_text") => (
            HostOp::FsWriteText,
            Some("files.write"),
            2,
            HostResult::Unit,
        ),
        ("aster.fs", "exists") => (HostOp::FsExists, Some("files.read"), 1, HostResult::Bool),
        ("aster.fs", "remove") => (
            HostOp::FsDelete,
            Some(PERMISSION_FILES_DELETE),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "list") => (
            HostOp::FsList,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::String,
        ),
        ("aster.fs", "size") => (
            HostOp::FsSize,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::I64,
        ),
        ("aster.fs", "create_dir") => (
            HostOp::FsCreateDir,
            Some(PERMISSION_FILES_CREATE),
            1,
            HostResult::Unit,
        ),
        ("aster.clipboard", "read_text") => (
            HostOp::ClipboardReadText,
            Some(PERMISSION_CLIPBOARD_READ),
            0,
            HostResult::String,
        ),
        ("aster.clipboard", "write_text") => (
            HostOp::ClipboardWriteText,
            Some(PERMISSION_CLIPBOARD_WRITE),
            1,
            HostResult::Unit,
        ),
        ("aster.location", "get") => (
            HostOp::LocationGet,
            Some(PERMISSION_LOCATION_READ),
            0,
            HostResult::String,
        ),
        ("aster.camera", "capture") => (
            HostOp::CameraCapture,
            Some(PERMISSION_CAMERA_CAPTURE),
            0,
            HostResult::String,
        ),
        ("aster.screen", "capture") => (
            HostOp::ScreenCapture,
            Some(PERMISSION_SCREEN_CAPTURE),
            0,
            HostResult::String,
        ),
        ("aster.os", "platform") => (HostOp::OsPlatform, None, 0, HostResult::String),
        ("aster.os", "arch") => (HostOp::OsArch, None, 0, HostResult::String),
        ("aster.os", "hostname") => (HostOp::OsHostname, None, 0, HostResult::String),
        ("aster.os", "homedir") => (HostOp::OsHomedir, None, 0, HostResult::String),
        ("aster.os", "tmpdir") => (HostOp::OsTmpdir, None, 0, HostResult::String),
        ("aster.os", "uptime") => (HostOp::OsUptime, None, 0, HostResult::I64),
        ("aster.os", "total_memory") => (HostOp::OsTotalMemory, None, 0, HostResult::I64),
        ("aster.os", "free_memory") => (HostOp::OsFreeMemory, None, 0, HostResult::I64),
        ("aster.os", "cpus") => (HostOp::OsCpus, None, 0, HostResult::AnyRef),
        ("aster.os", "user_info") => (HostOp::OsUserInfo, None, 0, HostResult::AnyRef),
        ("aster.path", "join") => (HostOp::PathJoin, None, 2, HostResult::String),
        ("aster.path", "basename") => (HostOp::PathBasename, None, 1, HostResult::String),
        ("aster.path", "dirname") => (HostOp::PathDirname, None, 1, HostResult::String),
        ("aster.path", "extname") => (HostOp::PathExtname, None, 1, HostResult::String),
        ("aster.path", "normalize") => (HostOp::PathNormalize, None, 1, HostResult::String),
        ("aster.path", "is_absolute") => (HostOp::PathIsAbsolute, None, 1, HostResult::Bool),
        ("aster.path", "sep") => (HostOp::PathSep, None, 0, HostResult::String),
        ("aster.process", "argv") => (HostOp::ProcessArgv, None, 0, HostResult::AnyRef),
        ("aster.process", "env_get") => (
            HostOp::ProcessEnvGet,
            Some(PERMISSION_PROCESS_ENV),
            1,
            HostResult::String,
        ),
        ("aster.process", "env_set") => (
            HostOp::ProcessEnvSet,
            Some(PERMISSION_PROCESS_ENV),
            2,
            HostResult::Unit,
        ),
        ("aster.process", "cwd") => (HostOp::ProcessCwd, None, 0, HostResult::String),
        ("aster.process", "chdir") => (HostOp::ProcessChdir, None, 1, HostResult::Bool),
        ("aster.process", "pid") => (HostOp::ProcessPid, None, 0, HostResult::I32),
        ("aster.random", "bytes") => (HostOp::RandomBytes, None, 1, HostResult::String),
        ("aster.random", "number") => (HostOp::RandomNumber, None, 1, HostResult::I64),
        ("aster.fs", "is_file") => (
            HostOp::FsIsFile,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "is_dir") => (
            HostOp::FsIsDir,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "rename") => (
            HostOp::FsRename,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Bool,
        ),
        ("aster.fs", "copy") => (
            HostOp::FsCopy,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Bool,
        ),
        ("aster.fs", "append_text") => (
            HostOp::FsAppendText,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Unit,
        ),
        ("aster.net", "fetch") => (
            HostOp::NetFetch,
            Some(PERMISSION_NETWORK_REQUEST),
            3,
            HostResult::AnyRef,
        ),
        _ => return None,
    };
    Some(HostSpec {
        op,
        permission,
        params,
        result,
    })
}

/// Map `app://data/<path>` to a path relative to the user's data root.
///
/// The VM has already checked `files.read` or `files.write` before a host sees
/// this path. The host still confines it in case a service is called with
/// forged arguments or a future caller forgets the check.
pub fn app_data_path(app_id: &str, uri: &str) -> Option<String> {
    if !valid_app_id(app_id) {
        return None;
    }
    let rest = uri.strip_prefix("app://data/")?;
    if rest.is_empty() || rest.len() > 1024 || rest.starts_with('/') || rest.contains('\\') {
        return None;
    }
    for segment in rest.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.starts_with('.')
            || segment.chars().any(char::is_control)
        {
            return None;
        }
    }
    Some(alloc::format!("data/{app_id}/{rest}"))
}

fn valid_app_id(app_id: &str) -> bool {
    !app_id.is_empty()
        && app_id.len() <= 128
        && app_id != "."
        && app_id != ".."
        && !app_id.starts_with('.')
        && app_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_')
}

pub struct HostContext<'a> {
    pub memory: &'a mut LinearMemory,
    pub heap: &'a mut Heap,
    pub app_id: &'a str,
}

impl HostContext<'_> {
    pub fn string(&self, value: Value) -> Result<&str, HostError> {
        let reference = value.as_ref().map_err(|_| HostError::INVALID_ARGUMENT)?;
        self.heap
            .string(reference)
            .map_err(|_| HostError::INVALID_ARGUMENT)
    }
}

pub trait Host {
    fn call(
        &mut self,
        spec: HostSpec,
        args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError>;

    /// Ask the user for a declared but not-yet-granted permission. The default
    /// is deny: a host that cannot present a trusted sheet must not allow.
    fn authorize(&mut self, request: &ConsentRequest) -> ConsentDecision {
        let _ = request;
        ConsentDecision::Deny
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConsentDecision {
    Allow,
    Deny,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsentRequest {
    pub app_id: String,
    pub app_name: String,
    pub publisher: String,
    pub permission: String,
    pub reason: String,
    pub resource: String,
    pub consequence: String,
}

pub struct CapabilitySet {
    pub app_id: String,
    pub app_name: String,
    publisher: String,
    declared: Vec<PermissionRequest>,
    grants: Vec<String>,
}

impl CapabilitySet {
    pub fn from_manifest(manifest: &Manifest) -> Self {
        Self::from_manifest_with_grants(manifest, &[])
    }

    /// Build the capability set with grants the launcher already holds for this
    /// app session. A session grant is still only applied when the manifest
    /// declares the permission.
    pub fn from_manifest_with_grants(manifest: &Manifest, session_grants: &[String]) -> Self {
        let mut grants = Vec::new();
        for permission in &manifest.permissions {
            if BASELINE_PERMISSIONS.contains(&permission.kind.as_str())
                || session_grants.iter().any(|grant| grant == &permission.kind)
            {
                grants.push(permission.kind.clone());
            }
        }
        Self {
            app_id: manifest.id.clone(),
            app_name: manifest.name.clone(),
            publisher: manifest.publisher.clone(),
            declared: manifest.permissions.clone(),
            grants,
        }
    }

    pub fn is_declared(&self, kind: &str) -> bool {
        self.declared
            .iter()
            .any(|permission| permission.kind == kind)
    }

    pub fn holds(&self, kind: &str) -> bool {
        self.grants.iter().any(|grant| grant == kind)
    }

    pub fn grant(&mut self, kind: &str) {
        if !self.holds(kind) {
            self.grants.push(kind.to_string());
        }
    }

    pub fn revoke(&mut self, kind: &str) {
        self.grants.retain(|grant| grant != kind);
    }

    pub fn request(&self, permission: &str, resource: &str) -> ConsentRequest {
        let reason = self
            .declared
            .iter()
            .find(|request| request.kind == permission)
            .map(|request| request.reason.clone())
            .unwrap_or_default();
        let consequence = match permission {
            PERMISSION_NETWORK_REQUEST => {
                "Allow this destination for the current app session.".to_string()
            }
            PERMISSION_NOTIFICATIONS_POST => {
                "Allow this app to post notifications while it is open.".to_string()
            }
            PERMISSION_FILES_READ => {
                "Allow this app to read its private data files while it is open.".to_string()
            }
            PERMISSION_FILES_WRITE => {
                "Allow this app to write its private data files while it is open.".to_string()
            }
            _ => "Allow this capability for the current app session.".to_string(),
        };
        ConsentRequest {
            app_id: self.app_id.clone(),
            app_name: self.app_name.clone(),
            publisher: self.publisher.clone(),
            permission: permission.to_string(),
            reason,
            resource: resource.to_string(),
            consequence,
        }
    }
}
