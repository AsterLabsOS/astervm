# Juno SDK

The SDK is the developer-facing contract for AsterVM platform capabilities. It is
a set of `.juno` declaration files, one per importable module.

| File | Import | VM interface | Permissions |
|------|--------|--------------|-------------|
| `os/ui.juno` | `os:ui` | `aster.ui` | `ui.window` |
| `os/log.juno` | `os:log` | `aster.log` | `log.write` |
| `os/notify.juno` | `os:notify` | `aster.notify` | `notifications.post` |
| `os/fs.juno` | `os:fs` | `aster.fs` | `files.read`, `files.write`, `files.create`, `files.delete` |
| `os/clock.juno` | `os:clock` | `aster.clock` | `clock.coarse` |
| `os/net.juno` | `os:net` | `aster.net` | `network.request` |
| `os/clipboard.juno` | `os:clipboard` | `aster.clipboard` | `clipboard.read`, `clipboard.write` |
| `os/location.juno` | `os:location` | `aster.location` | `location.read` |
| `os/camera.juno` | `os:camera` | `aster.camera` | `camera.capture` |
| `os/screen.juno` | `os:screen` | `aster.screen` | `screen.capture` |
| `os/os.juno` | `os:os` | `aster.os` | none |
| `os/path.juno` | `os:path` | `aster.path` | none |
| `os/process.juno` | `os:process` | `aster.process` | `process.env` for environment access |
| `os/random.juno` | `os:random` | `aster.random` | none |
| `os/crypto.juno` | `os:crypto` | `aster.crypto` | none |

The compiler resolves every import through these files. For each declaration it
looks up the same interface and method in the VM host ABI. If the declaration
does not exist in the VM host ABI, compilation fails. If the ABI assigns a
permission, the package manifest must declare it.

The SDK describes capabilities; the VM enforces them. A platform can return
`UNAVAILABLE` for an operation it does not implement, but it cannot bypass the
VM capability check.

## Adding a function

1. Add the operation to `src/host.rs` (`HostOp` and `resolve`).
2. Add the matching `extern fn` to the SDK file.
3. Add or reuse the permission in the manifest catalog.
4. Implement it in `platform/desktop` and in the OS platform (or return
   `UNAVAILABLE`).
5. Mirror the ABI entry in the Juno compiler's target table.

An SDK file without a host resolver entry is a compile error.
