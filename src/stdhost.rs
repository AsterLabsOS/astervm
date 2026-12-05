//! Desktop host implementation for the standard SDK.
//!
//! This is the reference “any platform” host: file, clock, log, notification,
//! UI, and network operations are implemented with `std`, while the VM keeps
//! the same permission checks it uses on Aster.

use crate::error::HostError;
use crate::host::{
    ConsentDecision, ConsentRequest, Host, HostContext, HostOp, HostSpec, MAX_APP_FILE_BYTES,
    app_data_path,
};
use crate::value::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct DesktopHost {
    pub data_root: PathBuf,
    pub width: i32,
    pub height: i32,
    pub allow_consent: bool,
}

impl DesktopHost {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            width: 1280,
            height: 720,
            allow_consent: true,
        }
    }

    fn app_file(&self, app_id: &str, uri: &str) -> Result<PathBuf, HostError> {
        let relative = app_data_path(app_id, uri).ok_or(HostError::INVALID_ARGUMENT)?;
        Ok(self.data_root.join(relative))
    }
}

impl Host for DesktopHost {
    fn call(
        &mut self,
        spec: HostSpec,
        args: &[Value],
        context: &mut HostContext<'_>,
    ) -> Result<Value, HostError> {
        match spec.op {
            HostOp::LogWrite => {
                let text = context.string(args[0])?;
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "{text}");
                Ok(Value::Unit)
            }
            HostOp::UiWidth => Ok(Value::I32(self.width)),
            HostOp::UiHeight => Ok(Value::I32(self.height)),
            HostOp::UiClear
            | HostOp::UiFillRect
            | HostOp::UiFillRoundRect
            | HostOp::UiText
            | HostOp::UiPresent => Ok(Value::Unit),
            HostOp::NotifyPost => {
                let title = context.string(args[0])?;
                let body = context.string(args[1])?;
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "[notify] {title}: {body}");
                Ok(Value::Unit)
            }
            HostOp::NetRequest => {
                let url = context.string(args[0])?;
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "[net] unavailable: {url}");
                Err(HostError::UNAVAILABLE)
            }
            HostOp::ClockCoarseMs => {
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_millis() as i64)
                    .unwrap_or(0);
                Ok(Value::I64(millis))
            }
            HostOp::FsReadText => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let bytes = fs::read(&path).map_err(|_| HostError::NOT_FOUND)?;
                if bytes.len() > MAX_APP_FILE_BYTES {
                    return Err(HostError::QUOTA_EXCEEDED);
                }
                let text = std::str::from_utf8(&bytes).map_err(|_| HostError::INVALID_ARGUMENT)?;
                let reference = context
                    .heap
                    .string_ref(text)
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            HostOp::FsWriteText => {
                let uri = context.string(args[0])?;
                let contents = context.string(args[1])?;
                if contents.len() > MAX_APP_FILE_BYTES {
                    return Err(HostError::QUOTA_EXCEEDED);
                }
                let path = self.app_file(context.app_id, uri)?;
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|_| HostError::IO_ERROR)?;
                }
                fs::write(&path, contents.as_bytes()).map_err(|_| HostError::IO_ERROR)?;
                Ok(Value::Unit)
            }
            HostOp::FsExists => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                Ok(Value::Bool(Path::new(&path).is_file()))
            }
        }
    }

    fn authorize(&mut self, request: &ConsentRequest) -> ConsentDecision {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(
            stderr,
            "[consent] {} requests {} for {}",
            request.app_name, request.permission, request.resource
        );
        if self.allow_consent {
            ConsentDecision::Allow
        } else {
            ConsentDecision::Deny
        }
    }
}
