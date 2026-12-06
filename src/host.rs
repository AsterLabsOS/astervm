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
pub const PERMISSION_ACCOUNT_READ: &str = "account.read";
pub const PERMISSION_ASSETS_READ: &str = "assets.read";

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
    PERMISSION_ACCOUNT_READ,
    PERMISSION_ASSETS_READ,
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
    UiWindow,
    UiTree,
    UiStylesheet,
    UiWaitEvent,
    UiEditText,
    UiInputKey,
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
    AssetGet,
    AssetBytes,
    RuntimeKind,
    RuntimeUi,
    FsDelete,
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
    SystemInfo,
    OsUserInfo,
    AccountCurrent,
    PathJoin,
    PathBasename,
    PathDirname,
    PathExtname,
    PathNormalize,
    PathIsAbsolute,
    PathSep,
    ProcessArgv,
    ProcessCwd,
    ProcessChdir,
    ProcessPid,
    RandomBytes,
    RandomNumber,
    FsRename,
    FsCopy,
    FsAppendText,
    FsReaddir,
    FsStat,
    FsRealpath,
    FsTruncate,
    NetFetch,
    PathRelative,
    PathResolve,
    PathDelimiter,
    PathToNamespaced,
    OsRelease,
    OsType,
    OsMachine,
    OsEndianness,
    OsVersion,
    OsDevNull,
    OsEol,
    OsAvailableParallelism,
    OsLoadavg,
    OsNetworkInterfaces,
    ProcessEnv,
    ProcessArgv0,
    ProcessExecPath,
    ProcessExecArgv,
    ProcessPpid,
    ProcessPlatform,
    ProcessVersion,
    ProcessUptime,
    ProcessHrtime,
    ProcessMemoryUsage,
    ProcessCpuUsage,
    ProcessTitle,
    ProcessUmask,
    CryptoRandomUuid,
    CryptoTimingSafeEqual,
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
        ("aster.ui", "window") => (
            HostOp::UiWindow,
            Some(PERMISSION_UI_WINDOW),
            5,
            HostResult::Unit,
        ),
        ("aster.ui", "tree") => (
            HostOp::UiTree,
            Some(PERMISSION_UI_WINDOW),
            1,
            HostResult::Unit,
        ),
        ("aster.ui", "stylesheet") => (
            HostOp::UiStylesheet,
            Some(PERMISSION_UI_WINDOW),
            1,
            HostResult::Unit,
        ),
        ("aster.ui", "wait_event") => (
            HostOp::UiWaitEvent,
            Some(PERMISSION_UI_WINDOW),
            0,
            HostResult::AnyRef,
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
        ("aster.ui", "edit_text") => (
            HostOp::UiEditText,
            Some(PERMISSION_UI_WINDOW),
            5,
            HostResult::Unit,
        ),
        ("aster.ui", "input_key") => (
            HostOp::UiInputKey,
            Some(PERMISSION_UI_WINDOW),
            5,
            HostResult::AnyRef,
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
        ("aster.os", "homedir") => (
            HostOp::OsHomedir,
            Some(PERMISSION_ACCOUNT_READ),
            0,
            HostResult::String,
        ),
        ("aster.os", "tmpdir") => (HostOp::OsTmpdir, None, 0, HostResult::String),
        ("aster.os", "uptime") => (HostOp::OsUptime, None, 0, HostResult::I64),
        ("aster.os", "cpus") => (HostOp::OsCpus, None, 0, HostResult::AnyRef),
        ("aster.path", "join") => (HostOp::PathJoin, None, 2, HostResult::String),
        ("aster.path", "basename") => (HostOp::PathBasename, None, 1, HostResult::String),
        ("aster.path", "dirname") => (HostOp::PathDirname, None, 1, HostResult::String),
        ("aster.path", "extname") => (HostOp::PathExtname, None, 1, HostResult::String),
        ("aster.path", "normalize") => (HostOp::PathNormalize, None, 1, HostResult::String),

        ("aster.path", "isAbsolute") => (HostOp::PathIsAbsolute, None, 1, HostResult::Bool),
        ("aster.path", "sep") => (HostOp::PathSep, None, 0, HostResult::String),
        ("aster.process", "argv") => (HostOp::ProcessArgv, None, 0, HostResult::AnyRef),

        ("aster.process", "cwd") => (HostOp::ProcessCwd, None, 0, HostResult::String),
        ("aster.process", "chdir") => (HostOp::ProcessChdir, None, 1, HostResult::Bool),
        ("aster.process", "pid") => (HostOp::ProcessPid, None, 0, HostResult::I32),

        ("aster.random", "randomBytes") => (HostOp::RandomBytes, None, 1, HostResult::String),
        ("aster.random", "randomInt") => (HostOp::RandomNumber, None, 1, HostResult::I64),

        ("aster.net", "fetch") => (
            HostOp::NetFetch,
            Some(PERMISSION_NETWORK_REQUEST),
            3,
            HostResult::AnyRef,
        ),
        // Node-compatible aliases for the standard filesystem surface.
        ("aster.fs", "readFileSync") => (
            HostOp::FsReadText,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::String,
        ),
        ("aster.fs", "writeFileSync") => (
            HostOp::FsWriteText,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Unit,
        ),
        ("aster.fs", "appendFileSync") => (
            HostOp::FsAppendText,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Unit,
        ),
        ("aster.fs", "existsSync") => (
            HostOp::FsExists,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "accessSync") => (
            HostOp::FsExists,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "renameSync") => (
            HostOp::FsRename,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Bool,
        ),
        ("aster.fs", "copyFileSync") => (
            HostOp::FsCopy,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Bool,
        ),
        ("aster.fs", "unlinkSync") => (
            HostOp::FsDelete,
            Some(PERMISSION_FILES_DELETE),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "rmSync") => (
            HostOp::FsDelete,
            Some(PERMISSION_FILES_DELETE),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "rmdirSync") => (
            HostOp::FsDelete,
            Some(PERMISSION_FILES_DELETE),
            1,
            HostResult::Bool,
        ),
        ("aster.fs", "mkdirSync") => (
            HostOp::FsCreateDir,
            Some(PERMISSION_FILES_CREATE),
            1,
            HostResult::Unit,
        ),
        ("aster.fs", "readdirSync") => (
            HostOp::FsReaddir,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::AnyRef,
        ),
        ("aster.fs", "statSync") => (
            HostOp::FsStat,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::AnyRef,
        ),
        ("aster.fs", "lstatSync") => (
            HostOp::FsStat,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::AnyRef,
        ),
        ("aster.fs", "realpathSync") => (
            HostOp::FsRealpath,
            Some(PERMISSION_FILES_READ),
            1,
            HostResult::String,
        ),
        ("aster.fs", "truncateSync") => (
            HostOp::FsTruncate,
            Some(PERMISSION_FILES_WRITE),
            2,
            HostResult::Unit,
        ), // Node-compatible path surface.
        ("aster.path", "relative") => (HostOp::PathRelative, None, 2, HostResult::String),
        ("aster.path", "resolve") => (HostOp::PathResolve, None, 1, HostResult::String),
        ("aster.path", "delimiter") => (HostOp::PathDelimiter, None, 0, HostResult::String),
        ("aster.path", "toNamespacedPath") => {
            (HostOp::PathToNamespaced, None, 1, HostResult::String)
        }
        // Physical component inventory for the system-information app.
        ("aster.hardware", "info") => (HostOp::SystemInfo, None, 0, HostResult::AnyRef),
        // Node-compatible os surface.
        ("aster.os", "totalmem") => (HostOp::OsTotalMemory, None, 0, HostResult::I64),
        ("aster.os", "freemem") => (HostOp::OsFreeMemory, None, 0, HostResult::I64),
        ("aster.os", "userInfo") => (
            HostOp::OsUserInfo,
            Some(PERMISSION_ACCOUNT_READ),
            0,
            HostResult::AnyRef,
        ),
        // Assets are package-local and read-on-demand: the app asks for one
        // key and receives only that asset, never the whole package payload.
        ("aster.assets", "getPackageAsset") => (
            HostOp::AssetGet,
            Some(PERMISSION_ASSETS_READ),
            1,
            HostResult::String,
        ),
        ("aster.assets", "getPackageAssetBytes") => (
            HostOp::AssetBytes,
            Some(PERMISSION_ASSETS_READ),
            1,
            HostResult::AnyRef,
        ),
        // A service-backed account query. The host asks accountd for the
        // current record instead of trusting a cached caller-supplied value.
        // Safe value introspection for framework code. This never exposes the
        // object itself, only its runtime kind.
        ("aster.runtime", "kind") => (HostOp::RuntimeKind, None, 1, HostResult::I32),
        ("aster.runtime", "ui") => (HostOp::RuntimeUi, None, 0, HostResult::AnyRef),
        ("aster.account", "currentUser") => (
            HostOp::AccountCurrent,
            Some(PERMISSION_ACCOUNT_READ),
            0,
            HostResult::AnyRef,
        ),
        ("aster.os", "release") => (HostOp::OsRelease, None, 0, HostResult::String),
        ("aster.os", "type") => (HostOp::OsType, None, 0, HostResult::String),
        ("aster.os", "machine") => (HostOp::OsMachine, None, 0, HostResult::String),
        ("aster.os", "endianness") => (HostOp::OsEndianness, None, 0, HostResult::String),
        ("aster.os", "version") => (HostOp::OsVersion, None, 0, HostResult::String),
        ("aster.os", "devNull") => (HostOp::OsDevNull, None, 0, HostResult::String),
        ("aster.os", "EOL") => (HostOp::OsEol, None, 0, HostResult::String),
        ("aster.os", "availableParallelism") => {
            (HostOp::OsAvailableParallelism, None, 0, HostResult::I32)
        }
        ("aster.os", "loadavg") => (HostOp::OsLoadavg, None, 0, HostResult::AnyRef),
        ("aster.os", "networkInterfaces") => {
            (HostOp::OsNetworkInterfaces, None, 0, HostResult::AnyRef)
        }
        // Node-compatible process surface.
        ("aster.process", "env") => (
            HostOp::ProcessEnv,
            Some(PERMISSION_PROCESS_ENV),
            0,
            HostResult::AnyRef,
        ),
        ("aster.process", "argv0") => (HostOp::ProcessArgv0, None, 0, HostResult::String),
        ("aster.process", "execPath") => (HostOp::ProcessExecPath, None, 0, HostResult::String),
        ("aster.process", "execArgv") => (HostOp::ProcessExecArgv, None, 0, HostResult::AnyRef),
        ("aster.process", "ppid") => (HostOp::ProcessPpid, None, 0, HostResult::I32),
        ("aster.process", "platform") => (HostOp::ProcessPlatform, None, 0, HostResult::String),
        ("aster.process", "version") => (HostOp::ProcessVersion, None, 0, HostResult::String),
        ("aster.process", "uptime") => (HostOp::ProcessUptime, None, 0, HostResult::I64),
        ("aster.process", "hrtime") => (HostOp::ProcessHrtime, None, 0, HostResult::AnyRef),
        ("aster.process", "memoryUsage") => {
            (HostOp::ProcessMemoryUsage, None, 0, HostResult::AnyRef)
        }
        ("aster.process", "cpuUsage") => (HostOp::ProcessCpuUsage, None, 0, HostResult::AnyRef),
        ("aster.process", "title") => (HostOp::ProcessTitle, None, 0, HostResult::String),
        ("aster.process", "umask") => (HostOp::ProcessUmask, None, 0, HostResult::I32),
        // Node-compatible crypto basics.
        ("aster.crypto", "randomUUID") => (HostOp::CryptoRandomUuid, None, 0, HostResult::String),
        ("aster.crypto", "timingSafeEqual") => {
            (HostOp::CryptoTimingSafeEqual, None, 2, HostResult::Bool)
        }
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

    /// Values the host is retaining outside the VM register file. The collector
    /// marks these before sweeping.
    fn gc_roots(&self) -> &[Value] {
        &[]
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
