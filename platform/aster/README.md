# Aster Platform

The Aster OS implementation lives in `custom-os/kernel/src/app.rs`.

The kernel implements `aster_platform_contract::Platform` and runs packages through
`ContractHost`, which supplies the app manifest on every host call and consent
request. The kernel uses that manifest for launcher/session policy, while the VM
continues to enforce the capability checks before the platform is reached.

Required kernel dependency:

```toml
aster-platform-contract = { path = "../../astervm/platform/contracts" }
```
