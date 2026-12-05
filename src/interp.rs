//! AVM1 interpreter.

use crate::error::{HostError, TrapCode, VmError};
use crate::format::{Module, Type};
use crate::heap::{Heap, Object, TaskState};
use crate::host::{self, CapabilitySet, ConsentDecision, Host, HostContext, HostResult, HostSpec};
use crate::isa::{Imm, Instr, Op};
use crate::memory::LinearMemory;
use crate::value::Value;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub fuel: u64,
    pub max_call_depth: usize,
    pub max_heap_objects: usize,
    pub max_host_calls: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            fuel: 10_000_000,
            max_call_depth: 256,
            max_heap_objects: 16_384,
            max_host_calls: 10_000,
        }
    }
}

struct Frame {
    function: u32,
    pc: usize,
    regs: Vec<Value>,
    argc: usize,
}

struct AwaitFrame {
    depth: usize,
    dest: u8,
    task: u32,
}

struct Handler {
    depth: usize,
    target: usize,
}

fn uses_managed_values(module: &Module) -> bool {
    use crate::format::{Type, TypeDef};
    use crate::isa::Op;

    fn managed_type(ty: &Type) -> bool {
        matches!(
            ty,
            Type::String
                | Type::Bytes
                | Type::AnyRef
                | Type::Ref(_)
                | Type::Array(_)
                | Type::Map(_, _)
                | Type::Task(_)
                | Type::Function(_)
        )
    }

    for import in &module.imports {
        if let Some(TypeDef::Function(signature)) = module.types.get(import.type_index as usize) {
            if signature.params.iter().any(managed_type)
                || signature.result.as_ref().is_some_and(managed_type)
            {
                return true;
            }
        }
    }

    module.codes.iter().flatten().any(|instr| {
        matches!(
            instr.op,
            Op::StructNew
                | Op::StructGet
                | Op::StructSet
                | Op::ArrayNew
                | Op::ArrayLen
                | Op::ArrayGet
                | Op::ArraySet
                | Op::StringNew
                | Op::StringLen
                | Op::StringConcat
                | Op::StringEq
                | Op::StringByteAt
                | Op::StringSlice
                | Op::MapNew
                | Op::MapGet
                | Op::MapSet
                | Op::MapHas
                | Op::MapDelete
                | Op::MapLen
                | Op::MapKeyAt
                | Op::MapValueAt
                | Op::RefIsNull
                | Op::RefEq
                | Op::RefFunc
                | Op::ClosureNew
                | Op::CallClosure
                | Op::SpawnClosure
                | Op::CancelTask
                | Op::IsTaskCancelled
                | Op::ToString
        )
    })
}

pub struct Vm {
    pub module: Module,
    imports: Vec<HostSpec>,
    memory: LinearMemory,
    heap: Heap,
    frames: Vec<Frame>,
    awaits: Vec<AwaitFrame>,
    call_returns: Vec<(usize, u8)>,
    handlers: Vec<Handler>,
    catch_value: Option<Value>,
    fuel: u64,
    host_calls: u64,
    limits: Limits,
    managed_heap: bool,
}

impl Vm {
    pub fn new(module: Module, limits: Limits) -> Result<Self, VmError> {
        let managed_heap = module.managed_heap;
        if !managed_heap && uses_managed_values(&module) {
            return Err(VmError::Unsupported(
                "managed object operations in a manual-memory module",
            ));
        }
        let mut imports = Vec::with_capacity(module.imports.len());
        for (index, import) in module.imports.iter().enumerate() {
            let spec = host::resolve(&import.interface, &import.method)
                .ok_or(VmError::Unsupported("unknown import"))?;
            if import.kind == 2 {
                return Err(VmError::Unsupported("async import"));
            }
            let signature = module
                .import_type(index as u32)
                .ok_or(VmError::InvalidModule)?;
            if signature.params.len() != spec.params {
                return Err(VmError::InvalidModule);
            }
            let expected = match spec.result {
                HostResult::Unit => None,
                HostResult::I32 => Some(Type::I32),
                HostResult::I64 => Some(Type::I64),
                HostResult::Bool => Some(Type::Bool),
                HostResult::String => Some(Type::String),
                HostResult::AnyRef => Some(Type::AnyRef),
            };
            let result_matches = if spec.result == HostResult::Unit {
                signature.result.is_none() || signature.result == Some(Type::Unit)
            } else {
                signature.result == expected
            };
            if !result_matches {
                return Err(VmError::InvalidModule);
            }
            imports.push(spec);
        }

        let mut memory = LinearMemory::new(module.memory_initial_pages, module.memory_max_pages)?;
        for segment in &module.data {
            memory.write(segment.offset as u64, &segment.bytes)?;
        }

        Ok(Self {
            module,
            imports,
            memory,
            heap: Heap::new(limits.max_heap_objects),
            frames: Vec::new(),
            awaits: Vec::new(),
            call_returns: Vec::new(),
            handlers: Vec::new(),
            catch_value: None,
            fuel: limits.fuel,
            host_calls: 0,
            limits,
            managed_heap,
        })
    }

    pub fn memory(&self) -> &LinearMemory {
        &self.memory
    }

    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    fn collect_garbage<H: Host>(&mut self, host: &H) {
        let mut roots: Vec<Value> = Vec::new();
        for frame in &self.frames {
            roots.extend_from_slice(&frame.regs);
        }
        if let Some(value) = self.catch_value {
            roots.push(value);
        }
        for waiting in &self.awaits {
            roots.push(Value::Ref(waiting.task));
        }
        roots.extend_from_slice(host.gc_roots());
        self.heap.collect(&roots);
    }

    pub fn run<H: Host>(
        &mut self,
        export: &str,
        capabilities: &mut CapabilitySet,
        host: &mut H,
    ) -> Result<i32, VmError> {
        let declaration = self.module.export(export).ok_or(VmError::NoEntry)?.function;
        let signature = self
            .module
            .function_type(declaration)
            .ok_or(VmError::BadEntrySignature)?;
        if !signature.params.is_empty() || signature.result != Some(Type::I32) {
            return Err(VmError::BadEntrySignature);
        }

        self.frames.clear();
        self.awaits.clear();
        self.call_returns.clear();
        self.handlers.clear();
        self.catch_value = None;
        self.fuel = self.limits.fuel;
        self.host_calls = 0;
        self.push_frame(declaration, Vec::new())?;

        loop {
            if self.fuel == 0 {
                return Err(VmError::FuelExhausted);
            }
            self.fuel -= 1;

            if self.managed_heap && self.heap.should_collect() {
                self.collect_garbage(host);
            }

            let frame_index = self.frames.len() - 1;
            let function = self.frames[frame_index].function;
            let pc = self.frames[frame_index].pc;
            let instr = self
                .module
                .codes
                .get(function as usize)
                .and_then(|code| code.get(pc))
                .cloned()
                .ok_or(VmError::Trap(TrapCode::INTERNAL))?;
            self.frames[frame_index].pc += 1;

            match instr.op {
                Op::Nop => {}
                Op::Unreachable => return Err(VmError::Trap(TrapCode::UNREACHABLE)),
                Op::Trap => {
                    let code = match instr.imm {
                        Imm::U16(value) => TrapCode(value),
                        _ => TrapCode::INTERNAL,
                    };
                    return Err(VmError::Trap(code));
                }
                Op::Mov => {
                    let value = self.reg(instr.ra);
                    self.set_reg(instr.rd, value);
                }
                Op::Select => {
                    let condition = self.reg(instr.ra).as_bool()?;
                    let value = if condition {
                        self.reg(instr.rb)
                    } else {
                        self.reg(instr.rc)
                    };
                    self.set_reg(instr.rd, value);
                }
                Op::ConstI32 => {
                    let value = match instr.imm {
                        Imm::I32(value) => value,
                        _ => return Err(VmError::Trap(TrapCode::INTERNAL)),
                    };
                    self.set_reg(instr.rd, Value::I32(value));
                }
                Op::ConstI64 => {
                    let value = match instr.imm {
                        Imm::I64(value) => value,
                        _ => return Err(VmError::Trap(TrapCode::INTERNAL)),
                    };
                    self.set_reg(instr.rd, Value::I64(value));
                }
                Op::ConstF32 => {
                    let value = match instr.imm {
                        Imm::F32(value) => value,
                        _ => return Err(VmError::Trap(TrapCode::INTERNAL)),
                    };
                    self.set_reg(instr.rd, Value::F32(value));
                }
                Op::ConstF64 => {
                    let value = match instr.imm {
                        Imm::F64(value) => value,
                        _ => return Err(VmError::Trap(TrapCode::INTERNAL)),
                    };
                    self.set_reg(instr.rd, Value::F64(value));
                }
                Op::Jump => {
                    self.frames[frame_index].pc = instr.target as usize;
                }
                Op::BrIf => {
                    if self.reg(instr.ra).as_bool()? {
                        self.frames[frame_index].pc = instr.target as usize;
                    }
                }
                Op::BrIfNot => {
                    if !self.reg(instr.ra).as_bool()? {
                        self.frames[frame_index].pc = instr.target as usize;
                    }
                }
                Op::Call => {
                    let function = immediate_function(&instr)?;
                    let args = self.collect_args(instr.ra)?;
                    self.push_frame(function, args)?;
                }
                Op::Spawn => {
                    let function = immediate_function(&instr)?;
                    let args = self.collect_args(instr.ra)?;
                    let task = self.heap.task_ref(function, args)?;
                    self.set_reg(instr.rd, Value::Ref(task));
                }
                Op::Await => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let (state, cancelled, result, function, args) = {
                        let task = self.heap.task(reference)?;
                        (
                            task.state,
                            task.cancelled,
                            task.result,
                            task.function,
                            task.args.clone(),
                        )
                    };
                    if cancelled {
                        if let Ok(task) = self.heap.task_mut(reference) {
                            task.state = TaskState::Done;
                            task.result = Value::Unit;
                        }
                        return Err(VmError::Trap(TrapCode::CANCELLED));
                    } else {
                        match state {
                            TaskState::Done => self.set_reg(instr.rd, result),
                            TaskState::Running => {
                                return Err(VmError::Trap(TrapCode::INTERNAL));
                            }
                            TaskState::Pending => {
                                if let Ok(task) = self.heap.task_mut(reference) {
                                    task.state = TaskState::Running;
                                }
                                let depth = self.frames.len();
                                self.push_frame(function, args)?;
                                self.awaits.push(AwaitFrame {
                                    depth,
                                    dest: instr.rd,
                                    task: reference,
                                });
                            }
                        }
                    }
                }
                Op::CancelTask => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let task = self.heap.task_mut(reference)?;
                    let accepted = if task.state == TaskState::Done {
                        false
                    } else {
                        task.cancelled = true;
                        if task.state == TaskState::Pending {
                            task.state = TaskState::Done;
                            task.result = Value::Unit;
                        }
                        true
                    };
                    self.set_reg(instr.rd, Value::Bool(accepted));
                }
                Op::IsTaskCancelled => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let cancelled = self.heap.task(reference)?.cancelled;
                    self.set_reg(instr.rd, Value::Bool(cancelled));
                }
                Op::CallImport => {
                    let index = immediate_function(&instr)?;
                    let args = self.collect_args(instr.ra)?;
                    let result = self.invoke_import(index, args, capabilities, host)?;
                    self.set_reg(instr.rd, result);
                }
                Op::Ret => {
                    let result = self.frames[frame_index].regs[0];
                    self.frames.pop();
                    let depth = self.frames.len();
                    self.handlers.retain(|handler| handler.depth <= depth);
                    if let Some((_, dest)) =
                        self.call_returns.pop_if(|(marker, _)| *marker == depth)
                    {
                        self.set_reg(dest, result);
                        continue;
                    }
                    if let Some(awaited) = self.awaits.pop_if(|awaited| awaited.depth == depth) {
                        if let Ok(task) = self.heap.task_mut(awaited.task) {
                            task.state = TaskState::Done;
                            task.result = result;
                        }
                        self.set_reg(awaited.dest, result);
                        continue;
                    }
                    if self.frames.is_empty() {
                        if !self.awaits.is_empty() {
                            return Err(VmError::Trap(TrapCode::INTERNAL));
                        }
                        return match result {
                            Value::I32(value) => Ok(value),
                            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
                        };
                    }
                    self.set_reg(0, result);
                }

                Op::I32Add => {
                    self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_add(b))?
                }
                Op::I32Sub => {
                    self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_sub(b))?
                }
                Op::I32Mul => {
                    self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_mul(b))?
                }
                Op::I32DivS => self.div_i32(instr.rd, instr.ra, instr.rb, true)?,
                Op::I32DivU => self.div_i32(instr.rd, instr.ra, instr.rb, false)?,
                Op::I32RemS => self.rem_i32(instr.rd, instr.ra, instr.rb, true)?,
                Op::I32RemU => self.rem_i32(instr.rd, instr.ra, instr.rb, false)?,
                Op::I32And => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a & b)?,
                Op::I32Or => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a | b)?,
                Op::I32Xor => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| a ^ b)?,
                Op::I32Shl => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    a.wrapping_shl((b as u32) & 31)
                })?,
                Op::I32ShrS => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    a.wrapping_shr((b as u32) & 31)
                })?,
                Op::I32ShrU => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    ((a as u32) >> ((b as u32) & 31)) as i32
                })?,
                Op::I32Rotl => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u32).rotate_left((b as u32) & 31) as i32
                })?,
                Op::I32Rotr => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u32).rotate_right((b as u32) & 31) as i32
                })?,
                Op::I32Eq => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a == b)?,
                Op::I32Ne => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a != b)?,
                Op::I32LtS => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a < b)?,
                Op::I32LeS => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a <= b)?,
                Op::I32GtS => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a > b)?,
                Op::I32GeS => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| a >= b)?,
                Op::I32LtU => {
                    self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| (a as u32) < (b as u32))?
                }
                Op::I32LeU => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u32) <= (b as u32)
                })?,
                Op::I32GtU => {
                    self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| (a as u32) > (b as u32))?
                }
                Op::I32GeU => self.cmp_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u32) >= (b as u32)
                })?,
                Op::I32Eqz => {
                    let value = self.reg(instr.ra).as_i32()?;
                    self.set_reg(instr.rd, Value::Bool(value == 0));
                }
                Op::I32Clz => {
                    let value = self.reg(instr.ra).as_i32()? as u32;
                    self.set_reg(instr.rd, Value::I32(value.leading_zeros() as i32));
                }
                Op::I32Ctz => {
                    let value = self.reg(instr.ra).as_i32()? as u32;
                    self.set_reg(instr.rd, Value::I32(value.trailing_zeros() as i32));
                }
                Op::I32Popcnt => {
                    let value = self.reg(instr.ra).as_i32()? as u32;
                    self.set_reg(instr.rd, Value::I32(value.count_ones() as i32));
                }
                Op::I32WrapI64 => {
                    let value = self.reg(instr.ra).as_i64()? as i32;
                    self.set_reg(instr.rd, Value::I32(value));
                }

                Op::I64Add => {
                    self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_add(b))?
                }
                Op::I64Sub => {
                    self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_sub(b))?
                }
                Op::I64Mul => {
                    self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a.wrapping_mul(b))?
                }
                Op::I64DivS => self.div_i64(instr.rd, instr.ra, instr.rb, true)?,
                Op::I64DivU => self.div_i64(instr.rd, instr.ra, instr.rb, false)?,
                Op::I64RemS => self.rem_i64(instr.rd, instr.ra, instr.rb, true)?,
                Op::I64RemU => self.rem_i64(instr.rd, instr.ra, instr.rb, false)?,
                Op::I64And => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a & b)?,
                Op::I64Or => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a | b)?,
                Op::I64Xor => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| a ^ b)?,
                Op::I64Shl => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    a.wrapping_shl((b as u32) & 63)
                })?,
                Op::I64ShrS => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    a.wrapping_shr((b as u32) & 63)
                })?,
                Op::I64ShrU => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    ((a as u64) >> ((b as u32) & 63)) as i64
                })?,
                Op::I64Rotl => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u64).rotate_left((b as u32) & 63) as i64
                })?,
                Op::I64Rotr => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u64).rotate_right((b as u32) & 63) as i64
                })?,
                Op::I64Eq => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a == b)?,
                Op::I64Ne => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a != b)?,
                Op::I64LtS => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a < b)?,
                Op::I64LeS => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a <= b)?,
                Op::I64GtS => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a > b)?,
                Op::I64GeS => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| a >= b)?,
                Op::I64LtU => {
                    self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| (a as u64) < (b as u64))?
                }
                Op::I64LeU => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u64) <= (b as u64)
                })?,
                Op::I64GtU => {
                    self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| (a as u64) > (b as u64))?
                }
                Op::I64GeU => self.cmp_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    (a as u64) >= (b as u64)
                })?,
                Op::I64Eqz => {
                    let value = self.reg(instr.ra).as_i64()?;
                    self.set_reg(instr.rd, Value::Bool(value == 0));
                }
                Op::I64Clz => {
                    let value = self.reg(instr.ra).as_i64()? as u64;
                    self.set_reg(instr.rd, Value::I64(value.leading_zeros() as i64));
                }
                Op::I64Ctz => {
                    let value = self.reg(instr.ra).as_i64()? as u64;
                    self.set_reg(instr.rd, Value::I64(value.trailing_zeros() as i64));
                }
                Op::I64Popcnt => {
                    let value = self.reg(instr.ra).as_i64()? as u64;
                    self.set_reg(instr.rd, Value::I64(value.count_ones() as i64));
                }
                Op::I64ExtendI32S => {
                    let value = self.reg(instr.ra).as_i32()? as i64;
                    self.set_reg(instr.rd, Value::I64(value));
                }
                Op::I64ExtendI32U => {
                    let value = self.reg(instr.ra).as_i32()? as u32 as i64;
                    self.set_reg(instr.rd, Value::I64(value));
                }

                Op::F32Add => self.bin_f32(instr.rd, instr.ra, instr.rb, |a, b| a + b)?,
                Op::F32Sub => self.bin_f32(instr.rd, instr.ra, instr.rb, |a, b| a - b)?,
                Op::F32Mul => self.bin_f32(instr.rd, instr.ra, instr.rb, |a, b| a * b)?,
                Op::F32Div => self.bin_f32(instr.rd, instr.ra, instr.rb, |a, b| a / b)?,
                Op::F32Abs => {
                    let value = self.reg(instr.ra).as_f32()?.abs();
                    self.set_reg(instr.rd, Value::F32(value));
                }
                Op::F32Neg => {
                    let value = -self.reg(instr.ra).as_f32()?;
                    self.set_reg(instr.rd, Value::F32(value));
                }
                Op::F32Eq => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a == b)?,
                Op::F32Ne => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a != b)?,
                Op::F32Lt => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a < b)?,
                Op::F32Le => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a <= b)?,
                Op::F32Gt => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a > b)?,
                Op::F32Ge => self.cmp_f32(instr.rd, instr.ra, instr.rb, |a, b| a >= b)?,
                Op::F64Add => self.bin_f64(instr.rd, instr.ra, instr.rb, |a, b| a + b)?,
                Op::F64Sub => self.bin_f64(instr.rd, instr.ra, instr.rb, |a, b| a - b)?,
                Op::F64Mul => self.bin_f64(instr.rd, instr.ra, instr.rb, |a, b| a * b)?,
                Op::F64Div => self.bin_f64(instr.rd, instr.ra, instr.rb, |a, b| a / b)?,
                Op::F64Abs => {
                    let value = self.reg(instr.ra).as_f64()?.abs();
                    self.set_reg(instr.rd, Value::F64(value));
                }
                Op::F64Neg => {
                    let value = -self.reg(instr.ra).as_f64()?;
                    self.set_reg(instr.rd, Value::F64(value));
                }
                Op::F64Eq => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a == b)?,
                Op::F64Ne => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a != b)?,
                Op::F64Lt => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a < b)?,
                Op::F64Le => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a <= b)?,
                Op::F64Gt => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a > b)?,
                Op::F64Ge => self.cmp_f64(instr.rd, instr.ra, instr.rb, |a, b| a >= b)?,

                Op::MemSize => {
                    self.set_reg(instr.rd, Value::I32(self.memory.size() as i32));
                }
                Op::MemGrow => {
                    let delta = self.reg(instr.ra).as_usize()?;
                    let old = self.memory.grow(delta);
                    self.set_reg(instr.rd, Value::I32(old));
                }
                Op::I32Load8U => self.load_int(instr, 1, false, false)?,
                Op::I32Load8S => self.load_int(instr, 1, true, false)?,
                Op::I32Load16U => self.load_int(instr, 2, false, false)?,
                Op::I32Load16S => self.load_int(instr, 2, true, false)?,
                Op::I32Load32 => self.load_int(instr, 4, false, false)?,
                Op::I64Load8U => self.load_int(instr, 1, false, true)?,
                Op::I64Load8S => self.load_int(instr, 1, true, true)?,
                Op::I64Load16U => self.load_int(instr, 2, false, true)?,
                Op::I64Load16S => self.load_int(instr, 2, true, true)?,
                Op::I64Load32U => self.load_int(instr, 4, false, true)?,
                Op::I64Load32S => self.load_int(instr, 4, true, true)?,
                Op::I64Load64 => self.load_int(instr, 8, false, true)?,
                Op::F32Load => {
                    let address = self.address(instr.ra, &instr)?;
                    let bits = self.memory.read_u32(address)?;
                    self.set_reg(instr.rd, Value::F32(f32::from_bits(bits)));
                }
                Op::F64Load => {
                    let address = self.address(instr.ra, &instr)?;
                    let bits = self.memory.read_u64(address)?;
                    self.set_reg(instr.rd, Value::F64(f64::from_bits(bits)));
                }
                Op::I32Store8 => self.store_int(instr, 1)?,
                Op::I32Store16 => self.store_int(instr, 2)?,
                Op::I32Store32 => self.store_int(instr, 4)?,
                Op::I64Store8 => self.store_int(instr, 1)?,
                Op::I64Store16 => self.store_int(instr, 2)?,
                Op::I64Store32 => self.store_int(instr, 4)?,
                Op::I64Store64 => self.store_int(instr, 8)?,
                Op::F32Store => {
                    let address = self.address(instr.rd, &instr)?;
                    let value = self.reg(instr.ra).as_f32()?;
                    self.memory.write_u32(address, value.to_bits())?;
                }
                Op::F64Store => {
                    let address = self.address(instr.rd, &instr)?;
                    let value = self.reg(instr.ra).as_f64()?;
                    self.memory.write_u64(address, value.to_bits())?;
                }
                Op::MemCopy => {
                    let destination = self.address(instr.rd, &instr)?;
                    let source = self.address(instr.ra, &instr)?;
                    let length = self.reg(instr.rb).as_usize()?;
                    self.memory.copy(destination, source, length)?;
                }
                Op::MemFill => {
                    let destination = self.address(instr.rd, &instr)?;
                    let value = self.reg(instr.ra).as_i32()? as u8;
                    let length = self.reg(instr.rb).as_usize()?;
                    self.memory.fill(destination, value, length)?;
                }

                Op::StructNew => self.struct_new(&instr)?,
                Op::StructGet => self.struct_get(&instr)?,
                Op::StructSet => self.struct_set(&instr)?,
                Op::ArrayNew => self.array_new(&instr)?,
                Op::ArrayLen => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let length = match self.heap.get(reference)? {
                        Object::Array(values) => values.len(),
                        _ => return Err(VmError::Trap(TrapCode::BAD_CAST)),
                    };
                    self.set_reg(instr.rd, Value::I32(length as i32));
                }
                Op::ArrayGet => self.array_get(&instr)?,
                Op::ArraySet => self.array_set(&instr)?,
                Op::StringNew => self.string_new(&instr)?,
                Op::StringLen => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let length = self.heap.string(reference)?.len();
                    self.set_reg(instr.rd, Value::I32(length as i32));
                }
                Op::StringConcat => {
                    let left = self.reg(instr.ra).as_ref()?;
                    let right = self.reg(instr.rb).as_ref()?;
                    let mut value = String::from(self.heap.string(left)?);
                    value.push_str(self.heap.string(right)?);
                    let reference = self.heap.string_ref(&value)?;
                    self.set_reg(instr.rd, Value::Ref(reference));
                }
                Op::StringEq => {
                    let left = self.reg(instr.ra).as_ref()?;
                    let right = self.reg(instr.rb).as_ref()?;
                    let equal = self.heap.string(left)? == self.heap.string(right)?;
                    self.set_reg(instr.rd, Value::Bool(equal));
                }
                Op::StringByteAt => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let index = self.reg(instr.rb).as_usize()?;
                    let byte = self
                        .heap
                        .string(reference)?
                        .as_bytes()
                        .get(index)
                        .copied()
                        .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
                    self.set_reg(instr.rd, Value::I32(byte as i32));
                }
                Op::StringSlice => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let start = self.reg(instr.rb).as_usize()?;
                    let end = self.reg(instr.rc).as_usize()?;
                    let value = self.heap.string(reference)?.to_string();
                    if start > end || end > value.len() {
                        return Err(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS));
                    }
                    if !value.is_char_boundary(start) || !value.is_char_boundary(end) {
                        return Err(VmError::Trap(TrapCode::INVALID_UTF8));
                    }
                    let slice = &value[start..end];
                    let new_reference = self.heap.string_ref(slice)?;
                    self.set_reg(instr.rd, Value::Ref(new_reference));
                }
                Op::RefIsNull => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    self.set_reg(instr.rd, Value::Bool(reference == 0));
                }
                Op::RefEq => {
                    let left = self.reg(instr.ra).as_ref()?;
                    let right = self.reg(instr.rb).as_ref()?;
                    self.set_reg(instr.rd, Value::Bool(left == right));
                }
                Op::TypeOf => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let kind = self.heap.kind(reference)?;
                    self.set_reg(instr.rd, Value::I32(kind as i32));
                }

                Op::ConstNull => self.set_reg(instr.rd, Value::Ref(0)),
                Op::ConstUnit => self.set_reg(instr.rd, Value::Unit),
                Op::IsNullish => {
                    let value = self.reg(instr.ra);
                    let nullish = matches!(value, Value::Unit | Value::Ref(0));
                    self.set_reg(instr.rd, Value::Bool(nullish));
                }
                Op::ToString => {
                    let value = self.reg(instr.ra);
                    let text = match value {
                        Value::Unit => "undefined".to_string(),
                        Value::I32(value) => alloc::format!("{value}"),
                        Value::I64(value) => alloc::format!("{value}"),
                        Value::F32(value) => alloc::format!("{value}"),
                        Value::F64(value) => alloc::format!("{value}"),
                        Value::Bool(value) => alloc::format!("{value}"),
                        Value::Ref(0) => "null".to_string(),
                        Value::Ref(reference) => match self.heap.get(reference)? {
                            Object::String(value) => value.clone(),
                            _ => "[object]".to_string(),
                        },
                    };
                    let reference = self.heap.string_ref(&text)?;
                    self.set_reg(instr.rd, Value::Ref(reference));
                }
                Op::MapNew => {
                    let reference = self.heap.map_ref()?;
                    self.set_reg(instr.rd, Value::Ref(reference));
                }
                Op::MapGet => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let key = self.reg(instr.rb);
                    let entries = self.heap.map(map)?.to_vec();
                    let value = entries
                        .iter()
                        .find(|(entry, _)| self.heap.values_equal(*entry, key))
                        .map(|(_, value)| *value)
                        .unwrap_or(Value::Unit);
                    self.set_reg(instr.rd, value);
                }
                Op::MapSet => {
                    let map = self.reg(instr.rd).as_ref()?;
                    let key = self.reg(instr.ra);
                    let value = self.reg(instr.rb);
                    let position = self
                        .heap
                        .map(map)?
                        .iter()
                        .position(|(entry, _)| self.heap.values_equal(*entry, key));
                    match position {
                        Some(index) => self.heap.map_mut(map)?[index].1 = value,
                        None => self.heap.map_mut(map)?.push((key, value)),
                    }
                }
                Op::MapHas => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let key = self.reg(instr.rb);
                    let found = self
                        .heap
                        .map(map)?
                        .iter()
                        .any(|(entry, _)| self.heap.values_equal(*entry, key));
                    self.set_reg(instr.rd, Value::Bool(found));
                }
                Op::MapDelete => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let key = self.reg(instr.rb);
                    let position = self
                        .heap
                        .map(map)?
                        .iter()
                        .position(|(entry, _)| self.heap.values_equal(*entry, key));
                    if let Some(index) = position {
                        self.heap.map_mut(map)?.remove(index);
                    }
                    self.set_reg(instr.rd, Value::Bool(position.is_some()));
                }
                Op::MapLen => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let length = self.heap.map(map)?.len() as i32;
                    self.set_reg(instr.rd, Value::I32(length));
                }
                Op::MapKeyAt => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let index = self.reg(instr.rb).as_usize()?;
                    let key = self
                        .heap
                        .map(map)?
                        .get(index)
                        .map(|(key, _)| *key)
                        .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
                    self.set_reg(instr.rd, key);
                }
                Op::MapValueAt => {
                    let map = self.reg(instr.ra).as_ref()?;
                    let index = self.reg(instr.rb).as_usize()?;
                    let value = self
                        .heap
                        .map(map)?
                        .get(index)
                        .map(|(_, value)| *value)
                        .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
                    self.set_reg(instr.rd, value);
                }
                Op::ArgCount => {
                    let count = self
                        .frames
                        .last()
                        .map(|frame| frame.argc as i32)
                        .unwrap_or(0);
                    self.set_reg(instr.rd, Value::I32(count));
                }
                Op::ArgAt => {
                    let index = self.reg(instr.ra).as_usize()?;
                    let value = self
                        .frames
                        .last()
                        .and_then(|frame| {
                            if index < frame.argc {
                                frame.regs.get(index).copied()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(Value::Unit);
                    self.set_reg(instr.rd, value);
                }
                Op::RefFunc => {
                    let function = immediate_function(&instr)?;
                    let reference = self.heap.closure_ref(function, Value::Unit)?;
                    self.set_reg(instr.rd, Value::Ref(reference));
                }
                Op::ClosureNew => {
                    let function = immediate_function(&instr)?;
                    let env = self.reg(instr.ra);
                    let reference = self.heap.closure_ref(function, env)?;
                    self.set_reg(instr.rd, Value::Ref(reference));
                }
                Op::CallClosure => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let (function, env) = self.heap.closure(reference)?;
                    let mut args = vec![env];
                    args.extend(self.collect_args(instr.rb)?);
                    let depth = self.frames.len();
                    self.push_frame(function, args)?;
                    self.call_returns.push((depth, instr.rd));
                }
                Op::SpawnClosure => {
                    let reference = self.reg(instr.ra).as_ref()?;
                    let (function, env) = self.heap.closure(reference)?;
                    let mut args = vec![env];
                    args.extend(self.collect_args(instr.rb)?);
                    let task = self.heap.task_ref(function, args)?;
                    self.set_reg(instr.rd, Value::Ref(task));
                }
                Op::PushHandler => {
                    self.handlers.push(Handler {
                        depth: self.frames.len(),
                        target: instr.target as usize,
                    });
                }
                Op::PopHandler => {
                    self.handlers.pop();
                }
                Op::CatchValue => {
                    let value = self.catch_value.take().unwrap_or(Value::Unit);
                    self.set_reg(instr.rd, value);
                }
                Op::Throw => {
                    let value = self.reg(instr.ra);
                    loop {
                        let Some(handler) = self.handlers.pop() else {
                            return Err(VmError::Trap(TrapCode::UNHANDLED_EXCEPTION));
                        };
                        if handler.depth <= self.frames.len() {
                            self.frames.truncate(handler.depth);
                            if let Some(frame) = self.frames.last_mut() {
                                frame.pc = handler.target;
                            }
                            self.catch_value = Some(value);
                            break;
                        }
                    }
                }
                Op::I32Pow => self.bin_i32(instr.rd, instr.ra, instr.rb, |a, b| {
                    if b < 0 { 0 } else { a.wrapping_pow(b as u32) }
                })?,
                Op::I64Pow => self.bin_i64(instr.rd, instr.ra, instr.rb, |a, b| {
                    if b < 0 { 0 } else { a.wrapping_pow(b as u32) }
                })?,
                Op::F64Pow => self.bin_f64(instr.rd, instr.ra, instr.rb, libm::pow)?,

                Op::CallImportAsync | Op::CallIndirect | Op::Yield => {
                    return Err(VmError::Unsupported("control instruction"));
                }
                other => return Err(VmError::Unsupported(op_name(other))),
            }
        }
    }

    fn invoke_import<H: Host>(
        &mut self,
        index: u32,
        args: Vec<Value>,
        capabilities: &mut CapabilitySet,
        host: &mut H,
    ) -> Result<Value, VmError> {
        let spec = *self
            .imports
            .get(index as usize)
            .ok_or(VmError::Trap(TrapCode::INVALID_HANDLE))?;
        if args.len() != spec.params {
            return Err(VmError::Host(HostError::INVALID_ARGUMENT));
        }
        if self.host_calls >= self.limits.max_host_calls {
            return Err(VmError::Host(HostError::QUOTA_EXCEEDED));
        }
        self.host_calls += 1;

        if let Some(permission) = spec.permission
            && !capabilities.holds(permission)
        {
            if !capabilities.is_declared(permission) {
                return Err(VmError::Host(HostError::PERMISSION_DENIED));
            }
            let resource = self.consent_resource(spec, &args);
            let request = capabilities.request(permission, &resource);
            match host.authorize(&request) {
                ConsentDecision::Allow => capabilities.grant(permission),
                ConsentDecision::Deny => {
                    return Err(VmError::Host(HostError::PERMISSION_DENIED));
                }
            }
        }

        let mut context = HostContext {
            memory: &mut self.memory,
            heap: &mut self.heap,
            app_id: &capabilities.app_id,
        };
        let result = host
            .call(spec, &args, &mut context)
            .map_err(VmError::Host)?;
        match (spec.result, result) {
            (HostResult::Unit, Value::Unit) => Ok(Value::Unit),
            (HostResult::I32, Value::I32(_)) => Ok(result),
            (HostResult::I64, Value::I64(_)) => Ok(result),
            (HostResult::Bool, Value::Bool(_)) => Ok(result),
            (HostResult::String, Value::Ref(reference)) if self.heap.string(reference).is_ok() => {
                Ok(result)
            }
            (HostResult::AnyRef, Value::Ref(_)) => Ok(result),
            _ => Err(VmError::Host(HostError::INTERNAL)),
        }
    }

    fn consent_resource(&self, spec: HostSpec, args: &[Value]) -> String {
        match spec.op {
            crate::host::HostOp::NetRequest => args
                .first()
                .and_then(|value| value.as_ref().ok())
                .and_then(|reference| self.heap.string(reference).ok())
                .unwrap_or_default()
                .to_string(),
            _ => spec.permission.unwrap_or("unknown permission").to_string(),
        }
    }

    fn push_frame(&mut self, function: u32, args: Vec<Value>) -> Result<(), VmError> {
        if self.frames.len() >= self.limits.max_call_depth {
            return Err(VmError::CallDepthExceeded);
        }
        let declaration = self
            .module
            .functions
            .get(function as usize)
            .ok_or(VmError::InvalidModule)?;
        let registers = declaration.registers as usize;
        if args.len() > registers {
            return Err(VmError::InvalidModule);
        }
        let argc = args.len();
        let mut regs = vec![Value::Unit; registers];
        for (index, value) in args.into_iter().enumerate() {
            regs[index] = value;
        }
        self.frames.push(Frame {
            function,
            pc: 0,
            regs,
            argc,
        });
        Ok(())
    }

    fn collect_args(&self, count: u8) -> Result<Vec<Value>, VmError> {
        let frame = self
            .frames
            .last()
            .ok_or(VmError::Trap(TrapCode::INTERNAL))?;
        let count = count as usize;
        if count > frame.regs.len() {
            return Err(VmError::InvalidModule);
        }
        Ok(frame.regs[..count].to_vec())
    }

    fn reg(&self, index: u8) -> Value {
        self.frames
            .last()
            .and_then(|frame| frame.regs.get(index as usize).copied())
            .unwrap_or(Value::Unit)
    }

    fn set_reg(&mut self, index: u8, value: Value) {
        if let Some(frame) = self.frames.last_mut()
            && let Some(slot) = frame.regs.get_mut(index as usize)
        {
            *slot = value;
        }
    }

    fn bin_i32<F: FnOnce(i32, i32) -> i32>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_i32()?;
        let right = self.reg(rb).as_i32()?;
        self.set_reg(rd, Value::I32(operation(left, right)));
        Ok(())
    }

    fn bin_i64<F: FnOnce(i64, i64) -> i64>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_i64()?;
        let right = self.reg(rb).as_i64()?;
        self.set_reg(rd, Value::I64(operation(left, right)));
        Ok(())
    }

    fn bin_f32<F: FnOnce(f32, f32) -> f32>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_f32()?;
        let right = self.reg(rb).as_f32()?;
        self.set_reg(rd, Value::F32(operation(left, right)));
        Ok(())
    }

    fn bin_f64<F: FnOnce(f64, f64) -> f64>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_f64()?;
        let right = self.reg(rb).as_f64()?;
        self.set_reg(rd, Value::F64(operation(left, right)));
        Ok(())
    }

    fn cmp_i32<F: FnOnce(i32, i32) -> bool>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_i32()?;
        let right = self.reg(rb).as_i32()?;
        self.set_reg(rd, Value::Bool(operation(left, right)));
        Ok(())
    }

    fn cmp_i64<F: FnOnce(i64, i64) -> bool>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_i64()?;
        let right = self.reg(rb).as_i64()?;
        self.set_reg(rd, Value::Bool(operation(left, right)));
        Ok(())
    }

    fn cmp_f32<F: FnOnce(f32, f32) -> bool>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_f32()?;
        let right = self.reg(rb).as_f32()?;
        self.set_reg(rd, Value::Bool(operation(left, right)));
        Ok(())
    }

    fn cmp_f64<F: FnOnce(f64, f64) -> bool>(
        &mut self,
        rd: u8,
        ra: u8,
        rb: u8,
        operation: F,
    ) -> Result<(), VmError> {
        let left = self.reg(ra).as_f64()?;
        let right = self.reg(rb).as_f64()?;
        self.set_reg(rd, Value::Bool(operation(left, right)));
        Ok(())
    }

    fn div_i32(&mut self, rd: u8, ra: u8, rb: u8, signed: bool) -> Result<(), VmError> {
        let left = self.reg(ra).as_i32()?;
        let right = self.reg(rb).as_i32()?;
        if right == 0 {
            return Err(VmError::Trap(TrapCode::DIV_BY_ZERO));
        }
        let value = if signed {
            if left == i32::MIN && right == -1 {
                return Err(VmError::Trap(TrapCode::INTEGER_OVERFLOW));
            }
            left / right
        } else {
            ((left as u32) / (right as u32)) as i32
        };
        self.set_reg(rd, Value::I32(value));
        Ok(())
    }

    fn rem_i32(&mut self, rd: u8, ra: u8, rb: u8, signed: bool) -> Result<(), VmError> {
        let left = self.reg(ra).as_i32()?;
        let right = self.reg(rb).as_i32()?;
        if right == 0 {
            return Err(VmError::Trap(TrapCode::DIV_BY_ZERO));
        }
        let value = if signed {
            if left == i32::MIN && right == -1 {
                0
            } else {
                left % right
            }
        } else {
            ((left as u32) % (right as u32)) as i32
        };
        self.set_reg(rd, Value::I32(value));
        Ok(())
    }

    fn div_i64(&mut self, rd: u8, ra: u8, rb: u8, signed: bool) -> Result<(), VmError> {
        let left = self.reg(ra).as_i64()?;
        let right = self.reg(rb).as_i64()?;
        if right == 0 {
            return Err(VmError::Trap(TrapCode::DIV_BY_ZERO));
        }
        let value = if signed {
            if left == i64::MIN && right == -1 {
                return Err(VmError::Trap(TrapCode::INTEGER_OVERFLOW));
            }
            left / right
        } else {
            ((left as u64) / (right as u64)) as i64
        };
        self.set_reg(rd, Value::I64(value));
        Ok(())
    }

    fn rem_i64(&mut self, rd: u8, ra: u8, rb: u8, signed: bool) -> Result<(), VmError> {
        let left = self.reg(ra).as_i64()?;
        let right = self.reg(rb).as_i64()?;
        if right == 0 {
            return Err(VmError::Trap(TrapCode::DIV_BY_ZERO));
        }
        let value = if signed {
            if left == i64::MIN && right == -1 {
                0
            } else {
                left % right
            }
        } else {
            ((left as u64) % (right as u64)) as i64
        };
        self.set_reg(rd, Value::I64(value));
        Ok(())
    }

    fn address(&self, base: u8, instr: &Instr) -> Result<u64, VmError> {
        let base = self.reg(base).as_i64()?;
        let offset = match instr.imm {
            Imm::I32(value) => value as i64,
            Imm::U32(value) => value as i64,
            _ => 0,
        };
        (base as u64)
            .checked_add(offset as u64)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))
    }

    fn load_int(
        &mut self,
        instr: Instr,
        width: usize,
        signed: bool,
        wide: bool,
    ) -> Result<(), VmError> {
        let address = self.address(instr.ra, &instr)?;
        let bytes = self.memory.read(address, width)?;
        let mut raw = 0u64;
        for (index, byte) in bytes.iter().enumerate() {
            raw |= (*byte as u64) << (index * 8);
        }
        let value = if wide {
            let value = if signed {
                sign_extend(raw, width * 8)
            } else {
                raw
            } as i64;
            Value::I64(value)
        } else {
            let value = if signed {
                sign_extend(raw, width * 8) as u32
            } else {
                raw as u32
            } as i32;
            Value::I32(value)
        };
        self.set_reg(instr.rd, value);
        Ok(())
    }

    fn store_int(&mut self, instr: Instr, width: usize) -> Result<(), VmError> {
        let address = self.address(instr.rd, &instr)?;
        let value = self.reg(instr.ra).as_i64()? as u64;
        for index in 0..width {
            self.memory
                .write_u8(address + index as u64, (value >> (index * 8)) as u8)?;
        }
        Ok(())
    }

    fn type_field_count(&self, type_index: u32) -> Result<usize, VmError> {
        match self.module.types.get(type_index as usize) {
            Some(crate::format::TypeDef::Struct(fields)) => Ok(fields.len()),
            _ => Err(VmError::InvalidModule),
        }
    }

    fn struct_new(&mut self, instr: &Instr) -> Result<(), VmError> {
        let type_index = match instr.imm {
            Imm::I32(value) => value as u32,
            Imm::U32(value) => value,
            _ => return Err(VmError::InvalidModule),
        };
        let fields = self.type_field_count(type_index)?;
        let reference = self.heap.struct_ref(fields)?;
        self.set_reg(instr.rd, Value::Ref(reference));
        Ok(())
    }

    fn struct_get(&mut self, instr: &Instr) -> Result<(), VmError> {
        let reference = self.reg(instr.ra).as_ref()?;
        let field = match instr.imm {
            Imm::U16(value) => value as usize,
            Imm::I32(value) => value as u16 as usize,
            _ => return Err(VmError::InvalidModule),
        };
        let value = match self.heap.get(reference)? {
            Object::Struct(fields) => *fields
                .get(field)
                .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?,
            _ => return Err(VmError::Trap(TrapCode::BAD_CAST)),
        };
        self.set_reg(instr.rd, value);
        Ok(())
    }

    fn struct_set(&mut self, instr: &Instr) -> Result<(), VmError> {
        let reference = self.reg(instr.rd).as_ref()?;
        let value = self.reg(instr.ra);
        let field = match instr.imm {
            Imm::U16(value) => value as usize,
            Imm::I32(value) => value as u16 as usize,
            _ => return Err(VmError::InvalidModule),
        };
        match self.heap.get_mut(reference)? {
            Object::Struct(fields) => {
                let slot = fields
                    .get_mut(field)
                    .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
                *slot = value;
            }
            _ => return Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
        Ok(())
    }

    fn array_new(&mut self, instr: &Instr) -> Result<(), VmError> {
        let length = self.reg(instr.ra).as_usize()?;
        if length > 1_048_576 {
            return Err(VmError::HeapExhausted);
        }
        let reference = self.heap.array_ref(length)?;
        self.set_reg(instr.rd, Value::Ref(reference));
        Ok(())
    }

    fn array_get(&mut self, instr: &Instr) -> Result<(), VmError> {
        let reference = self.reg(instr.ra).as_ref()?;
        let index = self.reg(instr.rb).as_usize()?;
        let value = *self
            .heap
            .array(reference)?
            .get(index)
            .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
        self.set_reg(instr.rd, value);
        Ok(())
    }

    fn array_set(&mut self, instr: &Instr) -> Result<(), VmError> {
        let reference = self.reg(instr.rd).as_ref()?;
        let index = self.reg(instr.ra).as_usize()?;
        let value = self.reg(instr.rb);
        let array = self.heap.array_mut(reference)?;
        let slot = array
            .get_mut(index)
            .ok_or(VmError::Trap(TrapCode::INDEX_OUT_OF_BOUNDS))?;
        *slot = value;
        Ok(())
    }

    fn string_new(&mut self, instr: &Instr) -> Result<(), VmError> {
        let address = self.address(instr.ra, instr)?;
        let length = self.reg(instr.rb).as_usize()?;
        let bytes = self.memory.read(address, length)?;
        let text =
            core::str::from_utf8(bytes).map_err(|_| VmError::Trap(TrapCode::INVALID_UTF8))?;
        let reference = self.heap.string_ref(text)?;
        self.set_reg(instr.rd, Value::Ref(reference));
        Ok(())
    }
}

fn immediate_function(instr: &Instr) -> Result<u32, VmError> {
    match instr.imm {
        Imm::I32(value) if value >= 0 => Ok(value as u32),
        Imm::U32(value) => Ok(value),
        _ => Err(VmError::InvalidModule),
    }
}

fn sign_extend(value: u64, bits: usize) -> u64 {
    if bits >= 64 {
        return value;
    }
    let shift = 64 - bits;
    (((value << shift) as i64) >> shift) as u64
}

fn op_name(op: Op) -> &'static str {
    match op {
        Op::F32Ceil => "f32.ceil",
        Op::F32Floor => "f32.floor",
        Op::F32Trunc => "f32.trunc",
        Op::F32Nearest => "f32.nearest",
        Op::F32Min => "f32.min",
        Op::F32Max => "f32.max",
        Op::F32Copysign => "f32.copysign",
        Op::F64Ceil => "f64.ceil",
        Op::F64Floor => "f64.floor",
        Op::F64Trunc => "f64.trunc",
        Op::F64Nearest => "f64.nearest",
        Op::F64Min => "f64.min",
        Op::F64Max => "f64.max",
        Op::F64Copysign => "f64.copysign",
        _ => "instruction",
    }
}
