# Juno SDK

The SDK is the developer-facing contract for AVM host capabilities. It is a set
of `.juno` declaration files, one per importable module:

| File | Import | VM interface | Permission |
|------|--------|--------------|------------|
| `os/ui.juno` | `os:ui` | `aster.ui` | `ui.window` |
| `os/log.juno` | `os:log` | `aster.log` | `log.write` |
| `os/notify.juno` | `os:notify` | `aster.notify` | `notifications.post` |
| `os/fs.juno` | `os:fs` | `aster.fs` | `files.read`, `files.write` |
| `os/clock.juno` | `os:clock` | `aster.clock` | `clock.coarse` |
| `os/net.juno` | `os:net` | `aster.net` | `network.request` |

The compiler resolves every `import` through these files. For each declaration
it looks up the same interface and method in the target's host catalogue (the
Aster target mirrors `packages/avm/src/host.rs`). If the declaration does not
exist in the VM host ABI, compilation fails. If the VM host ABI assigns a
permission to the method, the package manifest must declare that permission.

Juno now writes primitive types in lowercase (`number`, `string`, `boolean`,
`long`, `void`). The legacy spellings (`Int`, `String`, `Bool`, `Long`, `Unit`)
remain accepted while the existing declarations migrate.

That relationship is deliberate: the SDK describes capabilities, but the VM
still checks every capability on every call. The compiler is a convenience, not
a security boundary.

## Adding a function

1. Add the host operation to `packages/avm/src/host.rs` (`resolve` and `HostOp`).
2. Implement it in the host that backs the target (kernel, tests, or a service).
3. Add the matching `extern fn` to the SDK file.
4. Add or update the permission in the manifest.

An SDK file without a host resolver entry is a compile error, so a developer
cannot accidentally depend on an unenforced function.
