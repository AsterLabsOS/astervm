# AsterVM

AsterVM is the portable execution environment for Aster applications. It owns the
bytecode format, verifier, interpreter, host ABI, package/manifest format, and the
standard Juno SDK. Operating systems provide capability implementations; they do
not own or fork the VM.

## Layout

```text
src/            VM, ISA, assembler, host ABI, package/manifest format
src/runtime.rs  portable package loader/runner
src/stdhost.rs  reference desktop host (std)
src/bin/        `astervm` command-line runner
sdk/            standard Juno SDK declarations (ui, fs, clock, net, log, notify)
```

## Platform contract

An application never links to the operating system. It imports capability-checked
host operations. A platform implements one trait:

```rust
pub trait Host {
    fn call(
        &mut self,
        spec: HostSpec,
        args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError>;

    fn authorize(&mut self, request: &ConsentRequest) -> ConsentDecision {
        ConsentDecision::Deny
    }
}
```

The VM validates the manifest, package, module, memory limits, and permissions
before the host is called. An OS can therefore support Aster apps by implementing
the standard host operations:

- `ui.window`
- `log.write`
- `clock.coarse`
- `files.read` / `files.write`
- `network.request`
- `notifications.post`

The manifest catalog already includes the wider capability set (camera,
microphone, location, clipboard, contacts, calendar, photos, USB, Bluetooth,
printing, input, automation, accessibility). Adding one to the standard ABI means
adding a `HostOp`, a `resolve` entry, an SDK declaration, and a host implementation.

## SDK

`sdk/os/*.juno` is the developer-facing contract. Juno resolves imports through
these files and refuses declarations that are not backed by the VM host ABI.
Because the SDK ships with the VM, every platform exposes the same source API.

## Running

```sh
astervm run app.avmpkg
astervm run app.avmpkg --data ./app-data
astervm run app.avmpkg --export main
```

The desktop host stores app files under `<data-root>/data/<app-id>/...`, prints
logs and notifications to stderr, implements coarse wall-clock time, and returns
`UNAVAILABLE` for network requests until a platform transport is installed.
UI calls are accepted and ignored by the headless runner.

Build the library without std (for kernels):

```sh
cargo build --no-default-features
```

Build the desktop runner:

```sh
cargo run --features std --bin astervm -- run app.avmpkg
```

## Embedding

```rust
use aster_avm::runtime::{run_package, RunOptions};
use aster_avm::stdhost::DesktopHost;

let mut host = DesktopHost::new("./data");
let code = run_package(&package_bytes, &mut host, RunOptions::default())?;
```

The caller can instead construct `Vm` directly for custom scheduling or to reuse
a loaded module.
