use crate::asm::{Assembler, ModuleBuilder};
use crate::consent::ConsentBroker;
use crate::error::{HostError, VmError};
use crate::format::{Module, Type};
use crate::heap::{Heap, Object};
use crate::host::{
    CapabilitySet, ConsentDecision, ConsentRequest, Host, HostContext, HostOp, HostSpec,
    app_data_path,
};
use crate::interp::{Limits, Vm};
use crate::isa::Op;
use crate::manifest;
use crate::memory::LinearMemory;
use crate::package;
use crate::value::Value;
use alloc::string::String;
use alloc::vec::Vec;

struct TestHost {
    authorize_calls: usize,
    allow: bool,
    calls: Vec<HostOp>,
}

impl TestHost {
    fn new(allow: bool) -> Self {
        Self {
            authorize_calls: 0,
            allow,
            calls: Vec::new(),
        }
    }
}

impl Host for TestHost {
    fn call(
        &mut self,
        spec: HostSpec,
        _args: &[Value],
        ctx: &mut HostContext<'_>,
    ) -> Result<Value, HostError> {
        self.calls.push(spec.op);
        match spec.op {
            HostOp::UiWidth | HostOp::UiHeight => Ok(Value::I32(42)),
            HostOp::LogWrite | HostOp::NotifyPost | HostOp::FsWriteText => Ok(Value::Unit),
            HostOp::FsExists => Ok(Value::Bool(true)),
            HostOp::FsReadText => {
                let reference = ctx
                    .heap
                    .string_ref("hello")
                    .map_err(|_| HostError::INTERNAL)?;
                Ok(Value::Ref(reference))
            }
            _ => Ok(Value::Unit),
        }
    }

    fn authorize(&mut self, _request: &ConsentRequest) -> ConsentDecision {
        self.authorize_calls += 1;
        if self.allow {
            ConsentDecision::Allow
        } else {
            ConsentDecision::Deny
        }
    }
}

fn run(module: Module, manifest: &str, allow: bool) -> (Result<i32, VmError>, TestHost) {
    let manifest = manifest::parse(manifest).expect("manifest");
    let mut capabilities = CapabilitySet::from_manifest(&manifest);
    let mut host = TestHost::new(allow);
    let mut vm = Vm::new(module, Limits::default()).expect("vm");
    let result = vm.run("main", &mut capabilities, &mut host);
    (result, host)
}

fn builder() -> ModuleBuilder {
    let mut builder = ModuleBuilder::new();
    builder.managed_heap();
    builder
}

fn manifest_with(permissions: &str) -> String {
    let mut text = String::from(
        "manifest-version = 1\n\
         id = \"com.example.test\"\n\
         name = \"Test\"\n\
         version = \"1.0.0\"\n\
         publisher = \"Test\"\n\
         entry = \"app.main\"\n\
         runtime = \"avm1\"\n\
         min-os = \"0.1\"\n",
    );
    text.push_str(permissions);
    text
}

fn return_42_module() -> Module {
    let mut asm = Assembler::new();
    asm.const_i32(0, 42);
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let function = builder.function(signature, 2);
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    Module::parse(&builder.build()).expect("module")
}

#[test]
fn runs_a_return_value() {
    let (result, _) = run(return_42_module(), &manifest_with(""), false);
    assert_eq!(result, Ok(42));
}

#[test]
fn runs_an_integer_loop() {
    let mut asm = Assembler::new();
    asm.const_i32(0, 0); // sum
    asm.const_i32(1, 1); // i
    asm.const_i32(2, 10); // limit
    asm.const_i32(3, 1); // one
    asm.label("loop");
    asm.reg3(Op::I32GtS, 4, 1, 2);
    asm.br_if(4, "done");
    asm.reg3(Op::I32Add, 0, 0, 1);
    asm.reg3(Op::I32Add, 1, 1, 3);
    asm.jump("loop");
    asm.label("done");
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let function = builder.function(signature, 8);
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(55));
}

#[test]
fn runs_spawn_and_await() {
    let mut worker = Assembler::new();
    worker.const_i32(0, 7);
    worker.ret();
    let (worker_code, worker_data) = worker.finish();

    let mut main = Assembler::new();
    main.spawn(0, 0, 0);
    main.await_value(1, 0);
    main.reg(Op::Mov, 0, 1);
    main.ret();
    let (main_code, mut data) = main.finish();
    data.extend(worker_data);

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let worker = builder.function(signature, 2);
    let main = builder.function(signature, 4);
    builder.code(worker, worker_code);
    builder.code(main, main_code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(7));
}

#[test]
fn cancels_a_pending_task() {
    let mut worker = Assembler::new();
    worker.const_i32(0, 7);
    worker.ret();
    let (worker_code, worker_data) = worker.finish();

    let mut main = Assembler::new();
    main.spawn(0, 0, 0);
    main.cancel_task(1, 0);
    main.is_task_cancelled(2, 0);
    main.br_if_not(1, "failed");
    main.br_if_not(2, "failed");
    main.const_i32(0, 1);
    main.ret();
    main.label("failed");
    main.const_i32(0, 0);
    main.ret();
    let (main_code, mut data) = main.finish();
    data.extend(worker_data);

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let worker = builder.function(signature, 2);
    let main = builder.function(signature, 4);
    builder.code(worker, worker_code);
    builder.code(main, main_code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(1));
}

#[test]
fn runs_maps_and_nullish_values() {
    let mut asm = Assembler::new();
    asm.map_new(0);
    asm.const_i32(1, 7);
    asm.const_i32(2, 42);
    asm.map_set(0, 1, 2);
    asm.map_get(3, 0, 1);
    asm.map_len(4, 0);
    asm.const_i32(5, 1);
    asm.reg3(Op::I32Add, 0, 3, 4);
    asm.reg3(Op::I32Add, 0, 0, 5);
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let main = builder.function(signature, 8);
    builder.code(main, code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(44));
}

#[test]
fn runs_closure_calls() {
    let mut callee = Assembler::new();
    callee.reg(Op::Mov, 0, 1);
    callee.const_i32(2, 1);
    callee.reg3(Op::I32Add, 0, 0, 2);
    callee.ret();
    let (callee_code, callee_data) = callee.finish();

    let mut main = Assembler::new();
    main.ref_func(5, 0);
    main.const_i32(0, 41);
    main.call_closure(1, 5, 1);
    main.reg(Op::Mov, 0, 1);
    main.ret();
    let (main_code, mut data) = main.finish();
    data.extend(callee_data);

    let mut builder = builder();
    let callee_sig = builder.type_function(&[Type::AnyRef, Type::I32], Some(Type::I32));
    let main_sig = builder.type_function(&[], Some(Type::I32));
    let callee = builder.function(callee_sig, 4);
    let main = builder.function(main_sig, 8);
    builder.code(callee, callee_code);
    builder.code(main, main_code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(42));
}

#[test]
fn runs_relaxed_arguments_and_arg_at() {
    let mut callee = Assembler::new();
    callee.const_i32(1, 2);
    callee.arg_at(2, 1);
    callee.reg(Op::Mov, 0, 2);
    callee.ret();
    let (callee_code, callee_data) = callee.finish();

    let mut main = Assembler::new();
    main.const_i32(0, 10);
    main.const_i32(1, 20);
    main.const_i32(2, 30);
    main.call(0, 3);
    main.reg(Op::Mov, 0, 0);
    main.ret();
    let (main_code, mut data) = main.finish();
    data.extend(callee_data);

    let mut builder = builder();
    let callee_sig = builder.type_function(&[Type::I32], Some(Type::I32));
    let main_sig = builder.type_function(&[], Some(Type::I32));
    let callee = builder.function(callee_sig, 4);
    let main = builder.function(main_sig, 4);
    builder.code(callee, callee_code);
    builder.code(main, main_code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(30));
}

#[test]
fn runs_throw_and_catch() {
    let mut asm = Assembler::new();
    asm.push_handler("caught");
    asm.const_i32(0, 99);
    asm.throw(0);
    asm.const_i32(0, 0);
    asm.ret();
    asm.label("caught");
    asm.catch_value(0);
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let main = builder.function(signature, 4);
    builder.code(main, code);
    builder.export("main", main);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(99));
}

#[test]
fn runs_linear_memory_strings_arrays_and_structs() {
    let mut asm = Assembler::new();
    let (text_offset, text_len) = asm.string("AVM");
    // String from the data section.
    asm.const_i32(0, text_offset as i32);
    asm.const_i32(1, text_len as i32);
    asm.string_new(2, 0, 1);
    asm.reg(Op::StringLen, 3, 2);
    // Linear memory store/load.
    asm.const_i32(4, 0x1234);
    asm.const_i32(5, 16);
    asm.mem_store(Op::I32Store32, 5, 4, 0);
    asm.mem_load(Op::I32Load32, 6, 5, 0);
    // Array set/get.
    asm.const_i32(7, 3);
    asm.array_new(8, 7, 0);
    asm.const_i32(9, 7);
    asm.reg3(Op::ArraySet, 8, 0, 9);
    asm.reg3(Op::ArrayGet, 10, 8, 0);
    // Struct set/get.
    asm.struct_new(11, 1);
    asm.const_i32(12, 99);
    asm.struct_set(11, 12, 0);
    asm.struct_get(0, 11, 0);
    // Return string length + memory value + array value + struct value.
    asm.reg3(Op::I32Add, 0, 0, 6);
    asm.reg3(Op::I32Add, 0, 0, 10);
    asm.reg3(Op::I32Add, 0, 0, 3);
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let struct_type = builder.type_struct(&[Type::I32]);
    assert_eq!(struct_type, 1);
    let function = builder.function(signature, 13);
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(3 + 0x1234 + 7 + 99));
}

#[test]
fn runs_string_slices() {
    let mut asm = Assembler::new();
    let (offset, length) = asm.string("hello");
    asm.const_i32(0, offset as i32);
    asm.const_i32(1, length as i32);
    asm.string_new(2, 0, 1);
    // "hello"[1..4] == "ell"
    asm.const_i32(3, 1);
    asm.const_i32(4, 4);
    asm.string_slice(5, 2, 3, 4);
    asm.reg(Op::StringLen, 0, 5);
    asm.ret();
    let (code, data) = asm.finish();

    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let function = builder.function(signature, 6);
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, _) = run(module, &manifest_with(""), false);
    assert_eq!(result, Ok(3));
}

#[test]
fn baseline_capability_is_granted_for_declared_ui() {
    let mut builder = builder();
    let ui_signature = builder.type_function(&[], Some(Type::I32));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.ui", "width", ui_signature, 1);
    let function = builder.function(main_signature, 2);
    let mut asm = Assembler::new();
    asm.call_import(0, 0);
    asm.ret();
    let (code, data) = asm.finish();
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let manifest =
        manifest_with("[[permissions]]\nkind = \"ui.window\"\nreason = \"Draw a window\"\n");
    let (result, host) = run(module, &manifest, false);
    assert_eq!(result, Ok(42));
    assert_eq!(host.authorize_calls, 0);
    assert_eq!(host.calls, vec![HostOp::UiWidth]);
}

#[test]
fn sensitive_capability_asks_once_then_runs() {
    let mut builder = builder();
    let notify_signature = builder.type_function(&[Type::String, Type::String], Some(Type::Unit));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.notify", "post", notify_signature, 1);
    let function = builder.function(main_signature, 4);
    let mut asm = Assembler::new();
    let (title_offset, title_len) = asm.string("Title");
    let (body_offset, body_len) = asm.string("Body");
    asm.const_i32(0, title_offset as i32);
    asm.const_i32(1, title_len as i32);
    asm.string_new(2, 0, 1);
    asm.const_i32(0, body_offset as i32);
    asm.const_i32(1, body_len as i32);
    asm.string_new(3, 0, 1);
    asm.reg(Op::Mov, 0, 2);
    asm.reg(Op::Mov, 1, 3);
    asm.call_import(0, 2);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let manifest =
        manifest_with("[[permissions]]\nkind = \"notifications.post\"\nreason = \"Say hello\"\n");
    let (result, host) = run(module, &manifest, true);
    assert_eq!(result, Ok(0));
    assert_eq!(host.authorize_calls, 1);
    assert_eq!(host.calls, vec![HostOp::NotifyPost]);
}

#[test]
fn denial_is_a_typed_host_error() {
    let mut builder = builder();
    let notify_signature = builder.type_function(&[Type::String, Type::String], Some(Type::Unit));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.notify", "post", notify_signature, 1);
    let function = builder.function(main_signature, 2);
    let mut asm = Assembler::new();
    asm.const_i32(0, 0); // null strings are still string arguments at the ABI edge
    asm.const_i32(1, 0);
    asm.call_import(0, 2);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let manifest =
        manifest_with("[[permissions]]\nkind = \"notifications.post\"\nreason = \"Say hello\"\n");
    let (result, host) = run(module, &manifest, false);
    assert_eq!(result, Err(VmError::Host(HostError::PERMISSION_DENIED)));
    assert_eq!(host.authorize_calls, 1);
}

#[test]
fn undeclared_capability_never_prompts() {
    let mut builder = builder();
    let notify_signature = builder.type_function(&[Type::String, Type::String], Some(Type::Unit));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.notify", "post", notify_signature, 1);
    let function = builder.function(main_signature, 2);
    let mut asm = Assembler::new();
    asm.const_i32(0, 0);
    asm.const_i32(1, 0);
    asm.call_import(0, 2);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let (result, host) = run(module, &manifest_with(""), true);
    assert_eq!(result, Err(VmError::Host(HostError::PERMISSION_DENIED)));
    assert_eq!(host.authorize_calls, 0);
}

#[test]
fn verifier_rejects_an_out_of_range_register() {
    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let function = builder.function(signature, 2);
    // i32.add r0, r0, r9 with register_count = 2.
    let word = ((Op::I32Add as u32) << 24) | (9u32 << 6);
    builder.code(function, word.to_le_bytes().to_vec());
    builder.export("main", function);
    builder.memory(1, 1);
    assert!(Module::parse(&builder.build()).is_err());
}

#[test]
fn verifier_rejects_bad_magic() {
    let mut bytes = module_bytes();
    bytes[0] = b'X';
    assert!(Module::parse(&bytes).is_err());
}

#[test]
fn manifest_rejects_unknown_permissions_and_insecure_network_targets() {
    let unknown = manifest_with("[[permissions]]\nkind = \"not.a.permission\"\nreason = \"x\"\n");
    assert!(manifest::parse(&unknown).is_err());

    let missing_reason = manifest_with("[[permissions]]\nkind = \"ui.window\"\nreason = \"\"\n");
    assert!(manifest::parse(&missing_reason).is_err());

    let no_destinations =
        manifest_with("[[permissions]]\nkind = \"network.request\"\nreason = \"x\"\n");
    assert!(manifest::parse(&no_destinations).is_err());

    let insecure = manifest_with(
        "[[permissions]]\nkind = \"network.request\"\nreason = \"x\"\n\
         destinations = [\"http://example.com\"]\n",
    );
    assert!(manifest::parse(&insecure).is_err());

    let secure = manifest_with(
        "[[permissions]]\nkind = \"network.request\"\nreason = \"x\"\n\
         destinations = [\"https://example.com\"]\n",
    );
    assert!(manifest::parse(&secure).is_ok());
}

#[test]
fn package_rejects_a_tampered_digest_and_duplicate_files() {
    let manifest = manifest_with("");
    let module = module_bytes();
    let bytes = package::build(
        &[
            ("manifest.toml", manifest.as_bytes()),
            ("modules/app.avmb", module.as_slice()),
        ],
        true,
    );
    let mut tampered = bytes.clone();
    tampered[package::HEADER_SIZE] ^= 0xFF;
    assert_eq!(
        package::Package::parse(&tampered).unwrap_err(),
        package::PackageError::DigestMismatch
    );

    let duplicate = package::build(
        &[
            ("manifest.toml", manifest.as_bytes()),
            ("manifest.toml", manifest.as_bytes()),
        ],
        true,
    );
    assert_eq!(
        package::Package::parse(&duplicate).unwrap_err(),
        package::PackageError::DuplicateFile
    );
}

#[test]
fn package_rejects_an_unreasonable_file_count_before_allocating() {
    let names: Vec<String> = (0..=package::MAX_FILES)
        .map(|index| format!("f{index}"))
        .collect();
    let empty: &[u8] = &[];
    let files: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), empty)).collect();
    let bytes = package::build(&files, true);
    assert_eq!(
        package::Package::parse(&bytes).unwrap_err(),
        package::PackageError::TooManyFiles
    );
}

#[test]
fn package_roundtrip_keeps_manifest_and_module() {
    let manifest = manifest_with("");
    let module = module_bytes();
    let bytes = package::build(
        &[
            ("manifest.toml", manifest.as_bytes()),
            ("modules/app.avmb", module.as_slice()),
        ],
        true,
    );
    let package = package::Package::parse(&bytes).expect("package");
    assert!(package.development);
    assert_eq!(package.manifest.id, "com.example.test");
    assert!(package.entry_module().is_some());
}

fn module_bytes() -> Vec<u8> {
    let mut asm = Assembler::new();
    asm.const_i32(0, 42);
    asm.ret();
    let (code, data) = asm.finish();
    let mut builder = builder();
    let signature = builder.type_function(&[], Some(Type::I32));
    let function = builder.function(signature, 2);
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    builder.build()
}

#[test]
fn consent_broker_suppresses_repeated_denials() {
    let mut broker = ConsentBroker::new(30_000, 4);
    let request = ConsentRequest {
        app_id: "com.example.test".into(),
        app_name: "Test".into(),
        publisher: "Test".into(),
        permission: "notifications.post".into(),
        reason: "Say hello".into(),
        resource: "notifications.post".into(),
        consequence: "Allow notifications".into(),
    };
    let mut prompts = 0;
    let first = broker.authorize(&request, 1_000, |_| {
        prompts += 1;
        ConsentDecision::Deny
    });
    assert_eq!(first, ConsentDecision::Deny);
    let second = broker.authorize(&request, 2_000, |_| {
        prompts += 1;
        ConsentDecision::Allow
    });
    assert_eq!(second, ConsentDecision::Deny);
    assert_eq!(prompts, 1);

    let later = broker.authorize(&request, 40_000, |_| {
        prompts += 1;
        ConsentDecision::Allow
    });
    assert_eq!(later, ConsentDecision::Allow);
    assert_eq!(prompts, 2);
}

#[test]
fn prompt_budget_is_bounded() {
    let mut broker = ConsentBroker::new(0, 2);
    let request = |permission: &str| ConsentRequest {
        app_id: "com.example.test".into(),
        app_name: "Test".into(),
        publisher: "Test".into(),
        permission: permission.into(),
        reason: "Reason".into(),
        resource: permission.into(),
        consequence: "Consequence".into(),
    };
    let mut prompts = 0;
    let mut decisions = Vec::new();
    for permission in ["a", "b", "c"] {
        let decision = broker.authorize(&request(permission), 0, |_| {
            prompts += 1;
            ConsentDecision::Allow
        });
        decisions.push(decision);
    }
    assert_eq!(
        decisions,
        vec![
            ConsentDecision::Allow,
            ConsentDecision::Allow,
            ConsentDecision::Deny
        ]
    );
    assert_eq!(prompts, 2);
    assert_eq!(broker.prompts(), 2);
}

#[test]
fn host_call_quota_is_enforced() {
    let mut builder = builder();
    let ui_signature = builder.type_function(&[], Some(Type::I32));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.ui", "width", ui_signature, 1);
    let function = builder.function(main_signature, 2);
    let mut asm = Assembler::new();
    asm.call_import(0, 0);
    asm.call_import(0, 0);
    asm.call_import(0, 0);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();
    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    let module = Module::parse(&builder.build()).expect("module");

    let manifest = manifest::parse(&manifest_with(
        "[[permissions]]\nkind = \"ui.window\"\nreason = \"Draw a window\"\n",
    ))
    .expect("manifest");
    let mut capabilities = CapabilitySet::from_manifest(&manifest);
    let mut host = TestHost::new(false);
    let mut vm = Vm::new(
        module,
        Limits {
            max_host_calls: 2,
            ..Limits::default()
        },
    )
    .expect("vm");
    let result = vm.run("main", &mut capabilities, &mut host);
    assert_eq!(result, Err(VmError::Host(HostError::QUOTA_EXCEEDED)));
    assert_eq!(host.calls.len(), 2);
}

#[test]
fn session_grants_only_apply_to_declared_permissions() {
    let manifest = manifest::parse(&manifest_with(
        "[[permissions]]\nkind = \"ui.window\"\nreason = \"Draw a window\"\n\n\
         [[permissions]]\nkind = \"notifications.post\"\nreason = \"Say hello\"\n",
    ))
    .expect("manifest");

    let grants = [
        String::from("notifications.post"),
        String::from("camera.capture"),
    ];
    let capabilities = CapabilitySet::from_manifest_with_grants(&manifest, &grants);
    assert!(capabilities.holds("ui.window"));
    assert!(capabilities.holds("notifications.post"));
    // A launcher grant cannot invent authority the manifest never declared.
    assert!(!capabilities.is_declared("camera.capture"));
    assert!(!capabilities.holds("camera.capture"));

    // Without a session grant the sensitive permission stays unheld.
    let capabilities = CapabilitySet::from_manifest(&manifest);
    assert!(capabilities.holds("ui.window"));
    assert!(!capabilities.holds("notifications.post"));
}

#[test]
fn heap_tracks_live_objects_and_enforces_its_limit() {
    let mut heap = Heap::new(2);
    assert!(heap.is_empty());

    let first = heap
        .alloc(Object::String(String::from("first")))
        .expect("first object");
    let second = heap
        .alloc(Object::String(String::from("second")))
        .expect("second object");
    assert_eq!((first, second), (1, 2));
    assert_eq!(heap.len(), 2);
    assert!(matches!(
        heap.alloc(Object::String(String::from("third"))),
        Err(VmError::HeapExhausted)
    ));
    assert!(heap.get(0).is_err());
    assert_eq!(heap.string(first).unwrap(), "first");
}

#[test]
fn vm_collects_dropped_strings_before_the_heap_limit() {
    let mut asm = Assembler::new();
    let (offset, length) = asm.string("garbage");
    let mut index = 0;
    while index < 200 {
        asm.const_i32(0, offset as i32);
        asm.const_i32(1, length as i32);
        asm.string_new(2, 0, 1);
        index += 1;
    }
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();

    let mut module = builder();
    let signature = module.type_function(&[], Some(Type::I32));
    let function = module.function(signature, 3);
    module.code(function, code);
    module.export("main", function);
    module.memory(1, 1);
    module.data(data);
    let module = Module::parse(&module.build()).expect("module");

    let manifest = manifest::parse(&manifest_with("")).expect("manifest");
    let mut capabilities = CapabilitySet::from_manifest(&manifest);
    let mut host = TestHost::new(true);
    let mut vm = Vm::new(
        module,
        Limits {
            fuel: 100_000,
            max_call_depth: 64,
            max_heap_objects: 8,
            max_host_calls: 0,
        },
    )
    .expect("vm");
    let result = vm.run("main", &mut capabilities, &mut host);
    assert_eq!(result, Ok(0));
}

#[test]
fn manual_modules_reject_managed_heap_operations() {
    let mut asm = Assembler::new();
    let (offset, length) = asm.string("x");
    asm.const_i32(0, offset as i32);
    asm.const_i32(1, length as i32);
    asm.string_new(2, 0, 1);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();

    let mut module = ModuleBuilder::new();
    let signature = module.type_function(&[], Some(Type::I32));
    let function = module.function(signature, 3);
    module.code(function, code);
    module.export("main", function);
    module.memory(1, 1);
    module.data(data);
    let module = Module::parse(&module.build()).expect("module");
    assert!(matches!(
        Vm::new(module, Limits::default()),
        Err(VmError::Unsupported(_))
    ));
}

#[test]
fn heap_collects_unreachable_objects_and_reuses_slots() {
    let mut heap = Heap::new(8);
    let first = heap.string_ref("first").expect("first");
    let second = heap.string_ref("second").expect("second");
    heap.collect(&[Value::Ref(first)]);
    assert_eq!(heap.len(), 1);
    assert_eq!(heap.string(first).unwrap(), "first");
    assert!(heap.get(second).is_err());

    let reused = heap.string_ref("third").expect("third");
    assert_eq!(reused, second);
    assert_eq!(heap.string(reused).unwrap(), "third");

    heap.collect(&[]);
    assert!(heap.is_empty());
    assert!(heap.get(reused).is_err());
}

#[test]
fn linear_memory_copy_handles_overlap_without_extra_allocation() {
    let mut memory = LinearMemory::new(1, 1).expect("memory");
    memory.write(0, b"ABCD").expect("write");

    memory.copy(2, 0, 4).expect("overlapping copy");
    assert_eq!(memory.read(0, 6).unwrap(), b"ABABCD");

    assert!(matches!(
        memory.copy(4094, 0, 4),
        Err(VmError::Trap(crate::error::TrapCode::MEMORY_OUT_OF_BOUNDS))
    ));
}

#[cfg(feature = "fixtures")]
#[test]
fn welcome_fixture_verifies_and_reaches_the_display() {
    let bytes = crate::fixtures::welcome_package();
    let package = package::Package::parse(&bytes).expect("welcome package");
    let module_bytes = package.entry_module().expect("entry module");
    let module = Module::parse(module_bytes).expect("welcome module");
    assert_eq!(package.manifest.id, "com.aster.welcome");

    let mut capabilities = CapabilitySet::from_manifest(&package.manifest);
    let mut host = TestHost::new(false);
    let mut vm = Vm::new(module, Limits::default()).expect("vm");
    let result = vm.run("main", &mut capabilities, &mut host);
    assert_eq!(result, Err(VmError::Host(HostError::PERMISSION_DENIED)));
    assert!(host.calls.contains(&HostOp::UiClear));
    assert!(host.calls.contains(&HostOp::UiFillRoundRect));
    assert!(host.calls.contains(&HostOp::UiText));
    assert!(host.calls.contains(&HostOp::UiPresent));
    assert_eq!(host.authorize_calls, 1);
}

fn fs_read_module() -> Module {
    let mut builder = builder();
    let import_signature = builder.type_function(&[Type::String], Some(Type::String));
    let main_signature = builder.type_function(&[], Some(Type::I32));
    builder.import("aster.fs", "readFileSync", import_signature, 1);
    let function = builder.function(main_signature, 4);

    let mut asm = Assembler::new();
    let (offset, length) = asm.string("app://data/notes.txt");
    asm.const_i32(0, offset as i32);
    asm.const_i32(1, length as i32);
    asm.string_new(2, 0, 1);
    asm.reg(Op::Mov, 0, 2);
    asm.call_import(0, 1);
    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();

    builder.code(function, code);
    builder.export("main", function);
    builder.memory(1, 1);
    builder.data(data);
    Module::parse(&builder.build()).expect("module")
}

#[test]
fn undeclared_file_read_is_denied_before_the_host() {
    let (result, host) = run(fs_read_module(), &manifest_with(""), true);
    assert_eq!(result, Err(VmError::Host(HostError::PERMISSION_DENIED)));
    assert!(host.calls.is_empty());
    assert_eq!(host.authorize_calls, 0);
}

#[test]
fn declared_file_read_still_needs_consent() {
    let manifest =
        manifest_with("[[permissions]]\nkind = \"files.read\"\nreason = \"Read app data\"\n");
    let (result, host) = run(fs_read_module(), &manifest, false);
    assert_eq!(result, Err(VmError::Host(HostError::PERMISSION_DENIED)));
    assert!(host.calls.is_empty());
    assert_eq!(host.authorize_calls, 1);
}

#[test]
fn granted_file_read_reaches_the_host() {
    let manifest =
        manifest_with("[[permissions]]\nkind = \"files.read\"\nreason = \"Read app data\"\n");
    let (result, host) = run(fs_read_module(), &manifest, true);
    assert_eq!(result, Ok(0));
    assert_eq!(host.calls, vec![HostOp::FsReadText]);
    assert_eq!(host.authorize_calls, 1);
}

#[test]
fn app_paths_are_confined_to_the_app_data_directory() {
    assert_eq!(
        app_data_path("com.example.app", "app://data/notes/today.txt").as_deref(),
        Some("data/com.example.app/notes/today.txt")
    );
    assert!(app_data_path("com.example.app", "app://data/../../os/system").is_none());
    assert!(app_data_path("com.example.app", "app://data//etc/passwd").is_none());
    assert!(app_data_path("com.example.app", "app://data\\..\\secret").is_none());
    assert!(app_data_path("com.example.app", "/etc/passwd").is_none());
    assert!(app_data_path("../escape", "app://data/file").is_none());
}

#[test]
fn account_and_asset_imports_require_their_permissions() {
    use crate::host::{HostOp, resolve};

    let homedir = resolve("aster.os", "homedir").expect("homedir import");
    assert_eq!(homedir.permission, Some("account.read"));
    let user_info = resolve("aster.os", "userInfo").expect("userInfo import");
    assert_eq!(user_info.permission, Some("account.read"));

    let asset = resolve("aster.assets", "getPackageAsset").expect("asset import");
    assert_eq!(asset.op, HostOp::AssetGet);
    assert_eq!(asset.permission, Some("assets.read"));
    assert_eq!(asset.params, 1);

    let bytes = resolve("aster.assets", "getPackageAssetBytes").expect("binary asset import");
    assert_eq!(bytes.op, HostOp::AssetBytes);
    assert_eq!(bytes.permission, Some("assets.read"));
    assert_eq!(bytes.params, 1);

    let account = resolve("aster.account", "currentUser").expect("account import");
    assert_eq!(account.op, HostOp::AccountCurrent);
    assert_eq!(account.permission, Some("account.read"));
    assert_eq!(account.params, 0);
}
