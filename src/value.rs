//! Value representation for AVM1.

use crate::error::{TrapCode, VmError};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Unit,
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    Bool(bool),
    /// Index zero is the null reference; live objects use `index + 1`.
    Ref(u32),
}

impl Value {
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Unit => "unit",
            Self::I32(_) => "i32",
            Self::I64(_) => "i64",
            Self::F32(_) => "f32",
            Self::F64(_) => "f64",
            Self::Bool(_) => "bool",
            Self::Ref(_) => "ref",
        }
    }

    pub fn as_i32(self) -> Result<i32, VmError> {
        match self {
            Self::I32(value) => Ok(value),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_i64(self) -> Result<i64, VmError> {
        match self {
            Self::I64(value) => Ok(value),
            Self::I32(value) => Ok(value as i64),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_f32(self) -> Result<f32, VmError> {
        match self {
            Self::F32(value) => Ok(value),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_f64(self) -> Result<f64, VmError> {
        match self {
            Self::F64(value) => Ok(value),
            Self::F32(value) => Ok(value as f64),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_bool(self) -> Result<bool, VmError> {
        match self {
            Self::Bool(value) => Ok(value),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_ref(self) -> Result<u32, VmError> {
        match self {
            Self::Ref(value) => Ok(value),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }

    pub fn as_usize(self) -> Result<usize, VmError> {
        match self {
            Self::I32(value) => Ok(value as u32 as usize),
            Self::I64(value) => Ok(value as u64 as usize),
            _ => Err(VmError::Trap(TrapCode::TYPE_MISMATCH)),
        }
    }
}
