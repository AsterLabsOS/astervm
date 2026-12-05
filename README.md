# AsterVM

AsterVM is the portable execution environment for Aster applications. It owns the
bytecode format, verifier, interpreter, host ABI, package/manifest format, and the
standard Juno SDK. Operating systems provide services; they do not fork the VM.

## Layout

```text
src/                  VM, ISA, assembler, host ABI, package/manifest format
src/runtime.rs        portable package loader/runner
platform/contracts/   `Platform` trait and `ContractHost` manifest adapter
platform/desktop/     reference std platform and `astervm` runner
platform/aster/       notes for the Aster OS implementation
sdk/os/               standard Juno SDK host declarations
sdk/lib/ui.juno       React-style UI framework (components, hooks, renderer)
```

## Platform contract

Every operating system implements `aster_platform_contract::Platform`:

```rust
pub trait Platform {
    fn call(
        &mut self,
        app: &AppContext<'_>,
        spec: HostSpec,
        args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError>;

    fn authorize(
        &mut self,
        app: &AppContext<'_>,
        request: &ConsentRequest,
    ) -> ConsentDecision {
        ConsentDecision::Deny
    }
}
```

`AppContext` carries the verified manifest:

```rust
pub struct AppContext<'a> {
    pub manifest: &'a Manifest,
}
```

Aster passes that manifest into its kernel policy. Other platforms may ignore it.
Capability checks still happen in the VM before any platform call.

Platforms implement only what they support and return
`HostError::UNAVAILABLE` for the rest.

## Standard SDK

```text
sdk/os/ui.juno         aster.ui       ui.window
sdk/os/log.juno        aster.log      log.write
sdk/os/notify.juno     aster.notify   notifications.post
sdk/os/clock.juno      aster.clock    clock.coarse
sdk/os/fs.juno         aster.fs       files.read/write/create/delete
sdk/os/net.juno        aster.net      network.request
sdk/os/clipboard.juno  aster.clipboard clipboard.read/write
sdk/os/location.juno   aster.location location.read
sdk/os/camera.juno     aster.camera   camera.capture
sdk/os/screen.juno     aster.screen   screen.capture
sdk/os/os.juno         aster.os       host OS information
sdk/os/path.juno       aster.path     path manipulation
sdk/os/process.juno    aster.process  argv/env/cwd/pid
sdk/os/random.juno     aster.random   random bytes/numbers
sdk/os/crypto.juno     aster.crypto   randomUUID/timingSafeEqual
sdk/os/runtime.juno    aster.runtime  kind/ui (framework state and introspection)
```

## UI framework

`sdk/lib/ui.juno` is imported as `aster:ui`. JSX lowers through the imported
namespace, function components receive props/children, and the renderer collects
all top-level `<Window>` trees:

```juno
import * as AsterUI from "aster:ui";
import { render, useState } from "aster:ui";

function App(): any {
  const [count, setCount] = useState(0);
  return (
    <Window title="Aster UI">
      <View direction="column" padding={16} gap={10}>
        <Text size={2}>{`Count: ${count}`}</Text>
        <Button onClick={() => setCount(count + 1)}>Increment</Button>
      </View>
    </Window>
  );
}

export function main(): number {
  render(<App />);
  return 0;
}
```

Intrinsics: `Window`, `View`, `Text`, `Button`, `Spacer`, `Fragment`.
Hooks: `useState` (returns a tuple `[value, setter]`), `useEffect`, `useMemo`,
`useRef`.

Each top-level `<Window>` becomes a retained window in a submitted scene. The
compositor paints all windows back-to-front in one pass, clips every window to
the part of the screen higher windows do not cover, and then draws the menu bar
and dock above them. `Window` accepts explicit `x`, `y`, `width`, and `height`
frame coordinates; without them a single window fills the desktop and multiple
windows cascade. Covered windows are skipped entirely.

`HostOp` and `resolve` in `src/host.rs` are the authoritative ABI. Adding a
standard operation means adding a `HostOp`, a `resolve` entry, an SDK
declaration, and platform implementations.

## Running

```sh
cargo run -p aster-platform-desktop --bin astervm -- run app.avmpkg
cargo run -p aster-platform-desktop --bin astervm -- run app.avmpkg --data ./app-data
cargo run -p aster-platform-desktop --bin astervm -- run app.avmpkg --export main
```

The desktop platform stores app files under `<data-root>/data/<app-id>/...`,
prints logs and notifications to stderr, implements wall-clock and monotonic
time, supports plain-HTTP `GET`/`POST`, sandboxes file operations, and returns
`UNAVAILABLE` for clipboard/location/camera/screen until a native transport is
installed. UI calls are accepted and ignored by the headless runner.

Build the VM library without std (for kernels):

```sh
cargo build -p aster-avm
```

## Embedding

```rust
use aster_avm::host::CapabilitySet;
use aster_avm::interp::Vm;
use aster_avm::runtime::load;
use aster_platform_contract::ContractHost;
use aster_platform_desktop::DesktopHost;

let loaded = load(&package_bytes)?;
let mut capabilities =
    CapabilitySet::from_manifest_with_grants(&loaded.manifest, &[]);
let mut vm = Vm::new(loaded.module, Limits::default())?;
let mut host = DesktopHost::new("./data");
let mut platform = ContractHost::new(&mut host, &loaded.manifest);
let code = vm.run(&loaded.export, &mut capabilities, &mut platform)?;
```

The desktop platform is the reference implementation for other operating systems.
