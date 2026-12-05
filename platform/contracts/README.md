# Platform Contract

Every operating system that runs Aster applications implements `Platform`.

```rust
pub trait Platform {
    fn call(&mut self, app: &AppContext<'_>, spec: HostSpec, args: &[Value], ctx: &mut HostContext<'_>) -> Result<Value, HostError>;
    fn authorize(&mut self, app: &AppContext<'_>, request: &ConsentRequest) -> ConsentDecision {
        ConsentDecision::Deny
    }
}
```

`AppContext` carries the verified application manifest:

```rust
pub struct AppContext<'a> {
    pub manifest: &'a Manifest,
}
```

What each platform does with it is up to the platform:

- **Aster** passes it to the kernel so launcher/session policy can inspect
  declared permissions, publisher identity, and app metadata.
- **Desktop** and other platforms may ignore it. The VM still enforces the
  manifest-declared capabilities before the platform is called.

`ContractHost` bridges `Platform` to `aster_avm::Host`. It supplies the manifest
on every call and authorization request:

```rust
let mut host = ContractHost::new(&mut platform, &manifest);
vm.run(&export, &mut capabilities, &mut host)?;
```

Implementations live under:

- `platform/desktop` — reference std implementation and `astervm` runner.
- `platform/aster` — pointer to the kernel implementation (`custom-os/kernel`).
