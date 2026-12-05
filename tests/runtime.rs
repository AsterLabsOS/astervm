#![cfg(feature = "fixtures")]

use aster_avm::Value;
use aster_avm::error::HostError;
use aster_avm::host::{ConsentDecision, ConsentRequest, Host, HostContext, HostOp, HostSpec};
use aster_avm::runtime::{RunOptions, run_package};

#[derive(Default)]
struct TestHost;

impl Host for TestHost {
    fn call(
        &mut self,
        spec: HostSpec,
        _args: &[Value],
        _ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError> {
        match spec.op {
            HostOp::UiWidth | HostOp::UiHeight => Ok(Value::I32(1280)),
            _ => Ok(Value::Unit),
        }
    }

    fn authorize(&mut self, _request: &ConsentRequest) -> ConsentDecision {
        ConsentDecision::Allow
    }
}

#[test]
fn portable_runtime_runs_a_package() {
    let package = aster_avm::fixtures::welcome_package();
    let mut host = TestHost;
    let code = run_package(&package, &mut host, RunOptions::default()).expect("run package");
    assert_eq!(code, 0);
}

#[test]
fn portable_runtime_rejects_a_tampered_package() {
    let mut package = aster_avm::fixtures::welcome_package();
    let last = package.len() - 1;
    package[last] ^= 0xff;
    let mut host = TestHost;
    assert!(run_package(&package, &mut host, RunOptions::default()).is_err());
}
