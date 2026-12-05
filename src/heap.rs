//! AVM object heap. Objects are addressed by opaque handles, never pointers.

use crate::error::{TrapCode, VmError};
use crate::value::Value;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub enum Object {
    String(String),
    Bytes(Vec<u8>),
    Array(Vec<Value>),
    Struct(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Closure { function: u32, env: Value },
    Task(Task),
}

#[derive(Clone, Debug)]
pub struct Task {
    pub function: u32,
    pub args: Vec<Value>,
    pub state: TaskState,
    pub result: Value,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskState {
    Pending,
    Running,
    Done,
}

pub struct Heap {
    objects: Vec<Object>,
    live: usize,
    limit: usize,
}

impl Heap {
    pub fn new(limit: usize) -> Self {
        Self {
            objects: Vec::new(),
            live: 0,
            limit,
        }
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    pub fn alloc(&mut self, object: Object) -> Result<u32, VmError> {
        if self.live >= self.limit {
            return Err(VmError::HeapExhausted);
        }
        // Objects are never freed yet, so a handle is just the slot index.
        // A free list belongs here when the GC lands.
        self.objects.push(object);
        self.live += 1;
        Ok(self.objects.len() as u32)
    }

    pub fn get(&self, reference: u32) -> Result<&Object, VmError> {
        if reference == 0 {
            return Err(VmError::Trap(TrapCode::NULL_REF));
        }
        self.objects
            .get(reference as usize - 1)
            .ok_or(VmError::Trap(TrapCode::INVALID_HANDLE))
    }

    pub fn get_mut(&mut self, reference: u32) -> Result<&mut Object, VmError> {
        if reference == 0 {
            return Err(VmError::Trap(TrapCode::NULL_REF));
        }
        self.objects
            .get_mut(reference as usize - 1)
            .ok_or(VmError::Trap(TrapCode::INVALID_HANDLE))
    }

    pub fn string(&self, reference: u32) -> Result<&str, VmError> {
        match self.get(reference)? {
            Object::String(value) => Ok(value),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn array(&self, reference: u32) -> Result<&[Value], VmError> {
        match self.get(reference)? {
            Object::Array(values) => Ok(values),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn array_mut(&mut self, reference: u32) -> Result<&mut Vec<Value>, VmError> {
        match self.get_mut(reference)? {
            Object::Array(values) => Ok(values),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn string_ref(&mut self, value: &str) -> Result<u32, VmError> {
        self.alloc(Object::String(value.to_string()))
    }

    pub fn map_ref(&mut self) -> Result<u32, VmError> {
        self.alloc(Object::Map(Vec::new()))
    }

    pub fn map(&self, reference: u32) -> Result<&[(Value, Value)], VmError> {
        match self.get(reference)? {
            Object::Map(entries) => Ok(entries),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn map_mut(&mut self, reference: u32) -> Result<&mut Vec<(Value, Value)>, VmError> {
        match self.get_mut(reference)? {
            Object::Map(entries) => Ok(entries),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn closure_ref(&mut self, function: u32, env: Value) -> Result<u32, VmError> {
        self.alloc(Object::Closure { function, env })
    }

    pub fn closure(&self, reference: u32) -> Result<(u32, Value), VmError> {
        match self.get(reference)? {
            Object::Closure { function, env } => Ok((*function, *env)),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn values_equal(&self, left: Value, right: Value) -> bool {
        match (left, right) {
            (Value::Ref(a), Value::Ref(b)) => {
                if a == b {
                    return true;
                }
                match (self.get(a), self.get(b)) {
                    (Ok(Object::String(a)), Ok(Object::String(b))) => a == b,
                    _ => false,
                }
            }
            _ => left == right,
        }
    }

    pub fn bytes_ref(&mut self, value: Vec<u8>) -> Result<u32, VmError> {
        self.alloc(Object::Bytes(value))
    }

    pub fn array_ref(&mut self, length: usize) -> Result<u32, VmError> {
        self.alloc(Object::Array(alloc::vec![Value::Unit; length]))
    }

    pub fn struct_ref(&mut self, fields: usize) -> Result<u32, VmError> {
        self.alloc(Object::Struct(alloc::vec![Value::Unit; fields]))
    }

    pub fn task_ref(&mut self, function: u32, args: Vec<Value>) -> Result<u32, VmError> {
        self.alloc(Object::Task(Task {
            function,
            args,
            state: TaskState::Pending,
            result: Value::Unit,
            cancelled: false,
        }))
    }

    pub fn task(&self, reference: u32) -> Result<&Task, VmError> {
        match self.get(reference)? {
            Object::Task(task) => Ok(task),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn task_mut(&mut self, reference: u32) -> Result<&mut Task, VmError> {
        match self.get_mut(reference)? {
            Object::Task(task) => Ok(task),
            _ => Err(VmError::Trap(TrapCode::BAD_CAST)),
        }
    }

    pub fn kind(&self, reference: u32) -> Result<u8, VmError> {
        Ok(match self.get(reference)? {
            Object::String(_) => 0x0D,
            Object::Bytes(_) => 0x0E,
            Object::Array(_) => 0x0A,
            Object::Struct(_) => 0x5F,
            Object::Map(_) => 0x0B,
            Object::Closure { .. } => 0x0C,
            Object::Task(_) => 0x09,
        })
    }
}
