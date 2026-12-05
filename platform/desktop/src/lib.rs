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
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct DesktopHost {
    pub data_root: PathBuf,
    pub width: i32,
    pub height: i32,
    pub allow_consent: bool,
    pub args: Vec<String>,
    started: Instant,
}

impl DesktopHost {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            width: 1280,
            height: 720,
            allow_consent: true,
            args: Vec::new(),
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
                let (status, _, _) = http_request("GET", url, None)?;
                Ok(Value::I32(status))
            }
            HostOp::NetGet => {
                let url = context.string(args[0])?;
                let (_, body, _) = http_request("GET", url, None)?;
                let reference = context
                    .heap
                    .string_ref(&body)
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            HostOp::NetPost => {
                let url = context.string(args[0])?;
                let body = context.string(args[1])?;
                let (_, response, _) = http_request("POST", url, Some(body))?;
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
            HostOp::OsPlatform => string_value(context, std::env::consts::OS),
            HostOp::OsArch => string_value(context, std::env::consts::ARCH),
            HostOp::OsHostname => {
                let name = std::env::var("COMPUTERNAME")
                    .or_else(|_| std::env::var("HOSTNAME"))
                    .unwrap_or_else(|_| "localhost".to_string());
                string_value(context, &name)
            }
            HostOp::OsHomedir => {
                let home = std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .unwrap_or_default();
                string_value(context, &home)
            }
            HostOp::OsTmpdir => {
                let path = std::env::temp_dir();
                string_value(context, &path.to_string_lossy())
            }
            HostOp::OsUptime => Ok(Value::I64(self.started.elapsed().as_secs() as i64)),
            HostOp::OsTotalMemory | HostOp::OsFreeMemory => Err(HostError::UNAVAILABLE),
            HostOp::OsCpus => {
                let model = string_value(context, std::env::consts::ARCH)?;
                let map = map_of(context, &[("model", model), ("speed_mhz", Value::I32(0))])?;
                let array = context.heap.array_ref(1).map_err(|_| HostError::INTERNAL)?;
                if let Ok(values) = context.heap.array_mut(array) {
                    values[0] = map;
                }
                Ok(Value::Ref(array))
            }
            HostOp::OsUserInfo => {
                let user = std::env::var("USERNAME")
                    .or_else(|_| std::env::var("USER"))
                    .unwrap_or_default();
                let home = std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .unwrap_or_default();
                let user_value = string_value(context, &user)?;
                let home_value = string_value(context, &home)?;
                map_of(
                    context,
                    &[("username", user_value), ("homedir", home_value)],
                )
            }
            HostOp::PathJoin => {
                let left = context.string(args[0])?;
                let right = context.string(args[1])?;
                let joined = Path::new(left).join(right);
                string_value(context, &joined.to_string_lossy())
            }
            HostOp::PathBasename => {
                let path = context.string(args[0])?;
                let name = Path::new(path)
                    .file_name()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                string_value(context, &name)
            }
            HostOp::PathDirname => {
                let path = context.string(args[0])?;
                let parent = Path::new(path)
                    .parent()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                string_value(context, &parent)
            }
            HostOp::PathExtname => {
                let path = context.string(args[0])?;
                let extension = Path::new(path)
                    .extension()
                    .map(|value| format!(".{}", value.to_string_lossy()))
                    .unwrap_or_default();
                string_value(context, &extension)
            }
            HostOp::PathNormalize => {
                let path = context.string(args[0])?;
                let normalized = Path::new(path).to_string_lossy().into_owned();
                string_value(context, &normalized)
            }
            HostOp::PathIsAbsolute => {
                let path = context.string(args[0])?;
                Ok(Value::Bool(Path::new(path).is_absolute()))
            }
            HostOp::PathSep => {
                let separator = MAIN_SEPARATOR.to_string();
                string_value(context, &separator)
            }
            HostOp::ProcessArgv => {
                let array = context
                    .heap
                    .array_ref(self.args.len())
                    .map_err(|_| HostError::INTERNAL)?;
                for (index, argument) in self.args.iter().enumerate() {
                    let value = string_value(context, argument)?;
                    if let Ok(values) = context.heap.array_mut(array) {
                        values[index] = value;
                    }
                }
                Ok(Value::Ref(array))
            }
            HostOp::ProcessEnvGet => {
                let name = context.string(args[0])?;
                let value = std::env::var(name).unwrap_or_default();
                string_value(context, &value)
            }
            HostOp::ProcessEnvSet => {
                let name = context.string(args[0])?.to_string();
                let value = context.string(args[1])?.to_string();
                // Environment mutation is process-global; the VM has already
                // checked process.env for this app.
                unsafe {
                    std::env::set_var(name, value);
                }
                Ok(Value::Unit)
            }
            HostOp::ProcessCwd => {
                let path = std::env::current_dir()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                string_value(context, &path)
            }
            HostOp::ProcessChdir => {
                let path = context.string(args[0])?;
                Ok(Value::Bool(std::env::set_current_dir(path).is_ok()))
            }
            HostOp::ProcessPid => Ok(Value::I32(std::process::id() as i32)),
            HostOp::RandomBytes => {
                let count = args[0]
                    .as_usize()
                    .map_err(|_| HostError::INVALID_ARGUMENT)?
                    .min(4096);
                let mut bytes = vec![0u8; count];
                getrandom::fill(&mut bytes).map_err(|_| HostError::INTERNAL)?;
                let text = bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                string_value(context, &text)
            }
            HostOp::RandomNumber => {
                let max = args[0].as_i64().map_err(|_| HostError::INVALID_ARGUMENT)?;
                if max <= 0 {
                    return Ok(Value::I64(0));
                }
                let mut bytes = [0u8; 8];
                getrandom::fill(&mut bytes).map_err(|_| HostError::INTERNAL)?;
                let value = u64::from_le_bytes(bytes) % max as u64;
                Ok(Value::I64(value as i64))
            }
            HostOp::FsIsFile => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                Ok(Value::Bool(path.is_file()))
            }
            HostOp::FsIsDir => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                Ok(Value::Bool(path.is_dir()))
            }
            HostOp::FsRename => {
                let from = context.string(args[0])?;
                let to = context.string(args[1])?;
                let from = self.app_file(context.app_id, from)?;
                let to = self.app_file(context.app_id, to)?;
                Ok(Value::Bool(fs::rename(from, to).is_ok()))
            }
            HostOp::FsCopy => {
                let from = context.string(args[0])?;
                let to = context.string(args[1])?;
                let from = self.app_file(context.app_id, from)?;
                let to = self.app_file(context.app_id, to)?;
                if let Some(parent) = to.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                Ok(Value::Bool(fs::copy(from, to).is_ok()))
            }
            HostOp::FsAppendText => {
                let uri = context.string(args[0])?;
                let contents = context.string(args[1])?;
                if contents.len() > MAX_APP_FILE_BYTES {
                    return Err(HostError::QUOTA_EXCEEDED);
                }
                let path = self.app_file(context.app_id, uri)?;
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .map_err(|_| HostError::IO_ERROR)?;
                file.write_all(contents.as_bytes())
                    .map_err(|_| HostError::IO_ERROR)?;
                Ok(Value::Unit)
            }
            HostOp::NetFetch => {
                let method = context.string(args[0])?.to_uppercase();
                let url = context.string(args[1])?;
                let body = context.string(args[2])?;
                let (status, response, content_type) = http_request(&method, url, Some(body))?;
                let body = string_value(context, &response)?;
                let content_type = string_value(context, &content_type)?;
                map_of(
                    context,
                    &[
                        ("status", Value::I32(status)),
                        ("body", body),
                        ("content_type", content_type),
                    ],
                )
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

fn string_value(context: &mut HostContext<'_>, value: &str) -> Result<Value, HostError> {
    let reference = context
        .heap
        .string_ref(value)
        .map_err(|_| HostError::INTERNAL)?;
    Ok(Value::Ref(reference))
}

fn map_of(context: &mut HostContext<'_>, entries: &[(&str, Value)]) -> Result<Value, HostError> {
    let map = context.heap.map_ref().map_err(|_| HostError::INTERNAL)?;
    for (key, value) in entries {
        let key = Value::Ref(
            context
                .heap
                .string_ref(key)
                .map_err(|_| HostError::INTERNAL)?,
        );
        context
            .heap
            .map_mut(map)
            .map_err(|_| HostError::INTERNAL)?
            .push((key, *value));
    }
    Ok(Value::Ref(map))
}

fn http_request(
    method: &str,
    url: &str,
    body: Option<&str>,
) -> Result<(i32, String, String), HostError> {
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
    let content_type = head
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-type") {
                Some(value.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_default();
    Ok((status, body, content_type))
}
