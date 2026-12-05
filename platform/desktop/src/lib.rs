//! Reference desktop platform for AsterVM.
//!
//! This is a complete standard SDK implementation for a normal hosted OS. It is
//! also the template for other platforms: implement [`Platform`], then run the
//! package through `ContractHost`.

use aster_avm::error::HostError;
use aster_avm::host::{
    ConsentDecision, ConsentRequest, HostContext, HostOp, HostSpec, MAX_APP_FILE_BYTES,
    app_data_path,
};
use aster_avm::value::Value;
use aster_platform_contract::{AppContext, Platform};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct DesktopHost {
    pub data_root: PathBuf,
    pub width: i32,
    pub height: i32,
    pub allow_consent: bool,
    started: Instant,
}

impl DesktopHost {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            width: 1280,
            height: 720,
            allow_consent: true,
            started: Instant::now(),
        }
    }

    fn app_file(&self, app_id: &str, uri: &str) -> Result<PathBuf, HostError> {
        let relative = app_data_path(app_id, uri).ok_or(HostError::INVALID_ARGUMENT)?;
        Ok(self.data_root.join(relative))
    }

    fn write_text(&self, app_id: &str, uri: &str, contents: &str) -> Result<(), HostError> {
        if contents.len() > MAX_APP_FILE_BYTES {
            return Err(HostError::QUOTA_EXCEEDED);
        }
        let path = self.app_file(app_id, uri)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| HostError::IO_ERROR)?;
        }
        fs::write(&path, contents.as_bytes()).map_err(|_| HostError::IO_ERROR)
    }
}

impl Platform for DesktopHost {
    fn call(
        &mut self,
        app: &AppContext<'_>,
        spec: HostSpec,
        args: &[Value],
        context: &mut HostContext<'_>,
    ) -> Result<Value, HostError> {
        let _ = app;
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
                let (status, _) = http_request("GET", url, None)?;
                Ok(Value::I32(status))
            }
            HostOp::NetGet => {
                let url = context.string(args[0])?;
                let (_, body) = http_request("GET", url, None)?;
                let reference = context
                    .heap
                    .string_ref(&body)
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            HostOp::NetPost => {
                let url = context.string(args[0])?;
                let body = context.string(args[1])?;
                let (_, response) = http_request("POST", url, Some(body))?;
                let reference = context
                    .heap
                    .string_ref(&response)
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            HostOp::ClockCoarseMs => {
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_millis() as i64)
                    .unwrap_or(0);
                Ok(Value::I64(millis))
            }
            HostOp::ClockMonotonicMs => Ok(Value::I64(self.started.elapsed().as_millis() as i64)),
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
                self.write_text(context.app_id, uri, contents)?;
                Ok(Value::Unit)
            }
            HostOp::FsExists => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                Ok(Value::Bool(path.exists()))
            }
            HostOp::FsDelete => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let removed = if path.is_dir() {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                Ok(Value::Bool(removed.is_ok()))
            }
            HostOp::FsList => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let mut names = Vec::new();
                let entries = fs::read_dir(&path).map_err(|_| HostError::NOT_FOUND)?;
                for entry in entries.flatten() {
                    names.push(entry.file_name().to_string_lossy().into_owned());
                }
                names.sort();
                let text = names.join("\n");
                let reference = context
                    .heap
                    .string_ref(&text)
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            HostOp::FsSize => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let size = fs::metadata(&path)
                    .map(|metadata| metadata.len() as i64)
                    .map_err(|_| HostError::NOT_FOUND)?;
                Ok(Value::I64(size))
            }
            HostOp::FsCreateDir => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                fs::create_dir_all(&path).map_err(|_| HostError::IO_ERROR)?;
                Ok(Value::Unit)
            }
            HostOp::ClipboardReadText
            | HostOp::ClipboardWriteText
            | HostOp::LocationGet
            | HostOp::CameraCapture
            | HostOp::ScreenCapture => Err(HostError::UNAVAILABLE),
        }
    }

    fn authorize(&mut self, app: &AppContext<'_>, request: &ConsentRequest) -> ConsentDecision {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(
            stderr,
            "[consent] {} ({}) requests {} for {}",
            request.app_name,
            app.id(),
            request.permission,
            request.resource
        );
        if self.allow_consent {
            ConsentDecision::Allow
        } else {
            ConsentDecision::Deny
        }
    }
}

fn http_request(method: &str, url: &str, body: Option<&str>) -> Result<(i32, String), HostError> {
    let rest = url.strip_prefix("http://").ok_or(HostError::UNAVAILABLE)?;
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(HostError::INVALID_ARGUMENT);
    }
    let address = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let mut addrs = address
        .to_socket_addrs()
        .map_err(|_| HostError::UNAVAILABLE)?;
    let socket = addrs.next().ok_or(HostError::UNAVAILABLE)?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(5))
        .map_err(|_| HostError::UNAVAILABLE)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let payload = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{payload}",
        len = payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|_| HostError::IO_ERROR)?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|_| HostError::IO_ERROR)?;
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or(HostError::UNAVAILABLE)?;
    let head = std::str::from_utf8(&response[..split]).map_err(|_| HostError::INVALID_ARGUMENT)?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<i32>().ok())
        .ok_or(HostError::UNAVAILABLE)?;
    let body_bytes = &response[split + 4..];
    let body = String::from_utf8_lossy(body_bytes).into_owned();
    Ok((status, body))
}
