//! Reference desktop platform for AsterVM.
//!
//! This is a complete standard SDK implementation for a normal hosted OS. It is
//! also the template for other platforms: implement [`Platform`], then run the
//! package through `ContractHost`.

use aster_avm::error::HostError;
use aster_avm::heap::Object;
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
use sysinfo::System;

pub struct DesktopHost {
    pub data_root: PathBuf,
    pub width: i32,
    pub height: i32,
    pub allow_consent: bool,
    pub args: Vec<String>,
    started: Instant,
    ui_state: Option<Value>,
    ui_log: bool,
    ui_windows: usize,
    ui_content: Option<(i32, i32)>,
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
            ui_state: None,
            ui_log: std::env::var_os("ASTERVM_UI_LOG").is_some(),
            ui_windows: 0,
            ui_content: None,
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
            HostOp::UiWidth => Ok(Value::I32(
                self.ui_content
                    .map(|content| content.0)
                    .unwrap_or(self.width),
            )),
            HostOp::UiHeight => Ok(Value::I32(
                self.ui_content
                    .map(|content| content.1)
                    .unwrap_or(self.height),
            )),
            HostOp::UiWindow => {
                let title = context.string(args[0])?.to_string();
                let x = args[1].as_i32().unwrap_or(0);
                let y = args[2].as_i32().unwrap_or(0);
                let width = args[3].as_i32().unwrap_or(0);
                let height = args[4].as_i32().unwrap_or(0);
                // Mirrors the compositor chrome at scale 1: one-pixel border
                // and a 40px title bar. The renderer only needs a consistent
                // client size for layout in this headless platform.
                self.ui_content = Some(((width - 2).max(0), (height - 41).max(0)));
                self.ui_windows += 1;
                if self.ui_log {
                    eprintln!("[ui] window {title:?} frame {width}x{height} at {x},{y}");
                }
                Ok(Value::Unit)
            }
            HostOp::UiTree => {
                if self.ui_log {
                    eprintln!("[ui] tree submitted");
                }
                Ok(Value::Unit)
            }
            HostOp::UiStylesheet => {
                let css = context.string(args[0])?;
                if self.ui_log {
                    eprintln!("[ui] stylesheet {} bytes", css.len());
                }
                Ok(Value::Unit)
            }
            HostOp::UiWaitEvent => Ok(Value::Ref(0)),
            HostOp::UiClear => {
                if self.ui_log {
                    eprintln!("[ui] clear");
                }
                Ok(Value::Unit)
            }
            HostOp::UiFillRect => {
                if self.ui_log {
                    eprintln!(
                        "[ui] fill {}x{} at {},{}",
                        args[2].as_i32().unwrap_or(0),
                        args[3].as_i32().unwrap_or(0),
                        args[0].as_i32().unwrap_or(0),
                        args[1].as_i32().unwrap_or(0)
                    );
                }
                Ok(Value::Unit)
            }
            HostOp::UiFillRoundRect => {
                if self.ui_log {
                    eprintln!(
                        "[ui] round {}x{} r{} at {},{}",
                        args[2].as_i32().unwrap_or(0),
                        args[3].as_i32().unwrap_or(0),
                        args[4].as_i32().unwrap_or(0),
                        args[0].as_i32().unwrap_or(0),
                        args[1].as_i32().unwrap_or(0)
                    );
                }
                Ok(Value::Unit)
            }
            HostOp::UiText => {
                let text = context.string(args[4])?;
                if self.ui_log {
                    eprintln!(
                        "[ui] text {}x{} at {},{}: {text}",
                        args[2].as_i32().unwrap_or(0),
                        args[3].as_i32().unwrap_or(0),
                        args[0].as_i32().unwrap_or(0),
                        args[1].as_i32().unwrap_or(0)
                    );
                }
                Ok(Value::Unit)
            }
            HostOp::UiPresent => {
                if self.ui_log {
                    eprintln!("[ui] present scene windows={}", self.ui_windows);
                }
                self.ui_windows = 0;
                self.ui_content = None;
                Ok(Value::Unit)
            }
            HostOp::RuntimeKind => {
                let value = args[0];
                let kind = match value {
                    Value::Unit => 5,
                    Value::Ref(0) => 6,
                    Value::I32(_) => 1,
                    Value::I64(_) => 2,
                    Value::F32(_) | Value::F64(_) => 3,
                    Value::Bool(_) => 4,
                    Value::Ref(reference) => context
                        .heap
                        .kind(reference)
                        .map_err(|_| HostError::INTERNAL)?
                        as i32,
                };
                Ok(Value::I32(kind))
            }
            HostOp::RuntimeUi => {
                if let Some(value) = self.ui_state {
                    return Ok(value);
                }
                let reference = context.heap.map_ref().map_err(|_| HostError::INTERNAL)?;
                let value = Value::Ref(reference);
                self.ui_state = Some(value);
                Ok(value)
            }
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
            HostOp::FsCreateDir => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                fs::create_dir_all(&path).map_err(|_| HostError::IO_ERROR)?;
                Ok(Value::Unit)
            }
            HostOp::OsPlatform => string_value(context, std::env::consts::OS),
            HostOp::OsArch => string_value(context, std::env::consts::ARCH),
            HostOp::OsHostname => {
                let name = System::host_name().unwrap_or_else(|| "localhost".to_string());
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
            HostOp::OsUptime => Ok(Value::I64(System::uptime() as i64)),
            HostOp::OsTotalMemory => {
                let system = System::new_all();
                Ok(Value::I64(system.total_memory() as i64))
            }
            HostOp::OsFreeMemory => {
                let mut system = System::new_all();
                system.refresh_memory();
                Ok(Value::I64(system.available_memory() as i64))
            }
            HostOp::OsCpus => {
                let system = System::new_all();
                let cpus = system.cpus();
                let array = context
                    .heap
                    .array_ref(cpus.len())
                    .map_err(|_| HostError::INTERNAL)?;
                for (index, cpu) in cpus.iter().enumerate() {
                    let model = string_value(context, cpu.brand())?;
                    let map = struct_of(
                        context,
                        &[
                            ("model", model),
                            ("speed_mhz", Value::I32(cpu.frequency() as i32)),
                        ],
                    )?;
                    if let Ok(values) = context.heap.array_mut(array) {
                        values[index] = map;
                    }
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
                struct_of(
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
                struct_of(
                    context,
                    &[
                        ("status", Value::I32(status)),
                        ("body", body),
                        ("content_type", content_type),
                    ],
                )
            }
            HostOp::FsReaddir => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let mut names = Vec::new();
                for entry in fs::read_dir(&path)
                    .map_err(|_| HostError::NOT_FOUND)?
                    .flatten()
                {
                    names.push(entry.file_name().to_string_lossy().into_owned());
                }
                names.sort();
                let array = context
                    .heap
                    .array_ref(names.len())
                    .map_err(|_| HostError::INTERNAL)?;
                for (index, name) in names.iter().enumerate() {
                    let value = string_value(context, name)?;
                    if let Ok(values) = context.heap.array_mut(array) {
                        values[index] = value;
                    }
                }
                Ok(Value::Ref(array))
            }
            HostOp::FsStat => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let metadata = fs::metadata(&path).map_err(|_| HostError::NOT_FOUND)?;
                let mtime = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_millis() as i64)
                    .unwrap_or(0);
                struct_of(
                    context,
                    &[
                        ("size", Value::I64(metadata.len() as i64)),
                        ("is_file", Value::Bool(metadata.is_file())),
                        ("is_directory", Value::Bool(metadata.is_dir())),
                        ("mtime_ms", Value::I64(mtime)),
                    ],
                )
            }
            HostOp::FsRealpath => {
                let uri = context.string(args[0])?;
                let path = self.app_file(context.app_id, uri)?;
                let path = fs::canonicalize(&path).unwrap_or(path);
                string_value(context, &path.to_string_lossy())
            }
            HostOp::FsTruncate => {
                let uri = context.string(args[0])?;
                let length = args[1].as_i64().map_err(|_| HostError::INVALID_ARGUMENT)?;
                if length < 0 {
                    return Err(HostError::INVALID_ARGUMENT);
                }
                let path = self.app_file(context.app_id, uri)?;
                let file = OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .map_err(|_| HostError::IO_ERROR)?;
                file.set_len(length as u64)
                    .map_err(|_| HostError::IO_ERROR)?;
                Ok(Value::Unit)
            }
            HostOp::PathRelative => {
                let from = context.string(args[0])?;
                let to = context.string(args[1])?;
                let relative = relative_path(Path::new(from), Path::new(to));
                string_value(context, &relative)
            }
            HostOp::PathResolve => {
                let path = context.string(args[0])?;
                let resolved = if Path::new(path).is_absolute() {
                    PathBuf::from(path)
                } else {
                    std::env::current_dir().unwrap_or_default().join(path)
                };
                string_value(context, &resolved.to_string_lossy())
            }
            HostOp::PathDelimiter => {
                let delimiter = if cfg!(windows) { ";" } else { ":" };
                string_value(context, delimiter)
            }
            HostOp::PathToNamespaced => {
                let path = context.string(args[0])?.to_string();
                string_value(context, &path)
            }
            HostOp::OsRelease => {
                let value = System::kernel_version().unwrap_or_else(|| "unknown".to_string());
                string_value(context, &value)
            }
            HostOp::OsType => {
                let value = System::name().unwrap_or_else(|| std::env::consts::OS.to_string());
                string_value(context, &value)
            }
            HostOp::OsMachine => string_value(context, std::env::consts::ARCH),
            HostOp::OsEndianness => {
                let value = if cfg!(target_endian = "little") {
                    "LE"
                } else {
                    "BE"
                };
                string_value(context, value)
            }
            HostOp::OsVersion => {
                let value = System::os_version().unwrap_or_else(|| "unknown".to_string());
                string_value(context, &value)
            }
            HostOp::OsDevNull => {
                let value = if cfg!(windows) { "NUL" } else { "/dev/null" };
                string_value(context, value)
            }
            HostOp::OsEol => {
                let value = if cfg!(windows) { "\r\n" } else { "\n" };
                string_value(context, value)
            }
            HostOp::OsAvailableParallelism => {
                let count = std::thread::available_parallelism()
                    .map(|value| value.get() as i32)
                    .unwrap_or(1);
                Ok(Value::I32(count))
            }
            HostOp::OsLoadavg => {
                let load = System::load_average();
                let array = context.heap.array_ref(3).map_err(|_| HostError::INTERNAL)?;
                if let Ok(values) = context.heap.array_mut(array) {
                    values[0] = Value::F64(load.one);
                    values[1] = Value::F64(load.five);
                    values[2] = Value::F64(load.fifteen);
                }
                Ok(Value::Ref(array))
            }
            HostOp::OsNetworkInterfaces => {
                let map = context.heap.map_ref().map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(map))
            }
            HostOp::ProcessEnv => {
                let map = context.heap.map_ref().map_err(|_| HostError::INTERNAL)?;
                for (name, value) in std::env::vars().take(512) {
                    let key = string_value(context, &name)?;
                    let value = string_value(context, &value)?;
                    if let Ok(entries) = context.heap.map_mut(map) {
                        entries.push((key, value));
                    }
                }
                Ok(Value::Ref(map))
            }
            HostOp::ProcessArgv0 => {
                let value = self.args.first().cloned().unwrap_or_default();
                string_value(context, &value)
            }
            HostOp::ProcessExecPath => {
                let path = std::env::current_exe()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                string_value(context, &path)
            }
            HostOp::ProcessExecArgv => {
                let array = context.heap.array_ref(0).map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(array))
            }
            HostOp::ProcessPpid => Ok(Value::I32(0)),
            HostOp::ProcessPlatform => string_value(context, std::env::consts::OS),
            HostOp::ProcessVersion => string_value(context, "v0.1.0"),
            HostOp::ProcessUptime => Ok(Value::I64(self.started.elapsed().as_secs() as i64)),
            HostOp::ProcessHrtime => {
                let elapsed = self.started.elapsed();
                let array = context.heap.array_ref(2).map_err(|_| HostError::INTERNAL)?;
                if let Ok(values) = context.heap.array_mut(array) {
                    values[0] = Value::I64(elapsed.as_secs() as i64);
                    values[1] = Value::I64(elapsed.subsec_nanos() as i64);
                }
                Ok(Value::Ref(array))
            }
            HostOp::ProcessMemoryUsage => struct_of(
                context,
                &[
                    ("rss", Value::I64(0)),
                    ("heapTotal", Value::I64(0)),
                    ("heapUsed", Value::I64(0)),
                    ("external", Value::I64(0)),
                ],
            ),
            HostOp::ProcessCpuUsage => struct_of(
                context,
                &[
                    (
                        "user",
                        Value::I64(self.started.elapsed().as_micros() as i64),
                    ),
                    ("system", Value::I64(0)),
                ],
            ),
            HostOp::ProcessTitle => string_value(context, "astervm"),
            HostOp::ProcessUmask => Ok(Value::I32(0o022)),
            HostOp::CryptoRandomUuid => {
                let mut bytes = [0u8; 16];
                getrandom::fill(&mut bytes).map_err(|_| HostError::INTERNAL)?;
                bytes[6] = (bytes[6] & 0x0f) | 0x40;
                bytes[8] = (bytes[8] & 0x3f) | 0x80;
                let hex = bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                let uuid = format!(
                    "{}-{}-{}-{}-{}",
                    &hex[0..8],
                    &hex[8..12],
                    &hex[12..16],
                    &hex[16..20],
                    &hex[20..32]
                );
                string_value(context, &uuid)
            }
            HostOp::CryptoTimingSafeEqual => {
                let left = context.string(args[0])?.as_bytes().to_vec();
                let right = context.string(args[1])?.as_bytes().to_vec();
                let equal = left.len() == right.len()
                    && left
                        .iter()
                        .zip(&right)
                        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                        == 0;
                Ok(Value::Bool(equal))
            }
            HostOp::ClipboardReadText
            | HostOp::ClipboardWriteText
            | HostOp::LocationGet
            | HostOp::CameraCapture
            | HostOp::ScreenCapture
            | HostOp::AssetGet
            | HostOp::AssetBytes
            | HostOp::AccountCurrent => Err(HostError::UNAVAILABLE),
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

fn struct_of(context: &mut HostContext<'_>, entries: &[(&str, Value)]) -> Result<Value, HostError> {
    let mut entries = entries.to_vec();
    entries.sort_by(|left, right| left.0.cmp(right.0));
    let structure = context
        .heap
        .struct_ref(entries.len())
        .map_err(|_| HostError::INTERNAL)?;
    if let Ok(Object::Struct(values)) = context.heap.get_mut(structure) {
        for (slot, (_, value)) in values.iter_mut().zip(entries) {
            *slot = value;
        }
    }
    Ok(Value::Ref(structure))
}

fn relative_path(from: &Path, to: &Path) -> String {
    use std::path::Component;
    let from_parts: Vec<Component> = from.components().collect();
    let to_parts: Vec<Component> = to.components().collect();
    let mut common = 0;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_parts.len() {
        parts.push("..".to_string());
    }
    for component in &to_parts[common..] {
        parts.push(component.as_os_str().to_string_lossy().into_owned());
    }
    parts.join("/")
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
