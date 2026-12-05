# Platforms

AsterVM defines the runtime and the SDK. Platforms provide the services.

```text
platform/
  contracts/   the `Platform` trait every OS implements
  desktop/     reference std implementation and `astervm` runner
  aster/       the Aster OS implementation (kernel in custom-os)
```

Every platform implements `aster_platform_contract::Platform`. The
`ContractHost` adapter supplies the verified application manifest on every call
and consent request, so platforms can apply their own policy:

- Aster passes the manifest into the kernel launcher/session policy.
- Desktop ignores it; the VM still enforces declared capabilities.
- New platforms can implement only the operations they support and return
  `HostError::UNAVAILABLE` for the rest.
