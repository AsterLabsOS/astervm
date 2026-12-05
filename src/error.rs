//! Stable AVM trap and host error codes.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrapCode(pub u16);

impl TrapCode {
    pub const UNREACHABLE: Self = Self(0x01);
    pub const BAD_CAST: Self = Self(0x02);
    pub const NULL_REF: Self = Self(0x03);
    pub const INDEX_OUT_OF_BOUNDS: Self = Self(0x04);
    pub const MEMORY_OUT_OF_BOUNDS: Self = Self(0x05);
    pub const DIV_BY_ZERO: Self = Self(0x06);
    pub const INTEGER_OVERFLOW: Self = Self(0x07);
    pub const INVALID_CONVERSION: Self = Self(0x08);
    pub const STACK_OVERFLOW: Self = Self(0x09);
    pub const FUEL_EXHAUSTED: Self = Self(0x0A);
    pub const HEAP_EXHAUSTED: Self = Self(0x0B);
    pub const TASK_LIMIT: Self = Self(0x0C);
    pub const INVALID_UTF8: Self = Self(0x0D);
    pub const INVALID_HANDLE: Self = Self(0x0E);
    pub const CANCELLED: Self = Self(0x0F);
    pub const PERMISSION_DENIED: Self = Self(0x10);
    pub const REVOKED: Self = Self(0x11);
    pub const QUOTA_EXCEEDED: Self = Self(0x12);
    pub const TIMEOUT: Self = Self(0x13);
    pub const HOST_ERROR: Self = Self(0x14);
    pub const INTERNAL: Self = Self(0x15);
    /// The interpreter rejected a dynamically mistyped value. A conforming
    /// module never reaches this trap because the verifier proves types.
    pub const TYPE_MISMATCH: Self = Self(0x16);
    /// A defined opcode or feature is not implemented by this runtime yet.
    pub const UNSUPPORTED: Self = Self(0x17);
    /// A thrown value reached the root of the task without a handler.
    pub const UNHANDLED_EXCEPTION: Self = Self(0x18);

    pub fn name(self) -> &'static str {
        match self {
            Self::UNREACHABLE => "unreachable",
            Self::BAD_CAST => "bad_cast",
            Self::NULL_REF => "null_ref",
            Self::INDEX_OUT_OF_BOUNDS => "index_out_of_bounds",
            Self::MEMORY_OUT_OF_BOUNDS => "memory_out_of_bounds",
            Self::DIV_BY_ZERO => "div_by_zero",
            Self::INTEGER_OVERFLOW => "integer_overflow",
            Self::INVALID_CONVERSION => "invalid_conversion",
            Self::STACK_OVERFLOW => "stack_overflow",
            Self::FUEL_EXHAUSTED => "fuel_exhausted",
            Self::HEAP_EXHAUSTED => "heap_exhausted",
            Self::TASK_LIMIT => "task_limit",
            Self::INVALID_UTF8 => "invalid_utf8",
            Self::INVALID_HANDLE => "invalid_handle",
            Self::CANCELLED => "cancelled",
            Self::PERMISSION_DENIED => "permission_denied",
            Self::REVOKED => "revoked",
            Self::QUOTA_EXCEEDED => "quota_exceeded",
            Self::TIMEOUT => "timeout",
            Self::HOST_ERROR => "host_error",
            Self::INTERNAL => "internal",
            Self::TYPE_MISMATCH => "type_mismatch",
            Self::UNSUPPORTED => "unsupported",
            Self::UNHANDLED_EXCEPTION => "unhandled_exception",
            _ => "unknown",
        }
    }
}

/// The stable HostError codes from the ISA specification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostError {
    pub code: i32,
}

impl HostError {
    pub const PERMISSION_DENIED: Self = Self { code: 1 };
    pub const REVOKED: Self = Self { code: 2 };
    pub const CANCELLED: Self = Self { code: 3 };
    pub const QUOTA_EXCEEDED: Self = Self { code: 4 };
    pub const NOT_FOUND: Self = Self { code: 5 };
    pub const INVALID_ARGUMENT: Self = Self { code: 6 };
    pub const BUSY: Self = Self { code: 7 };
    pub const IO_ERROR: Self = Self { code: 8 };
    pub const TIMEOUT: Self = Self { code: 9 };
    pub const UNAVAILABLE: Self = Self { code: 10 };
    pub const INTERNAL: Self = Self { code: 11 };

    pub fn name(self) -> &'static str {
        match self.code {
            1 => "permission_denied",
            2 => "revoked",
            3 => "cancelled",
            4 => "quota_exceeded",
            5 => "not_found",
            6 => "invalid_argument",
            7 => "busy",
            8 => "io_error",
            9 => "timeout",
            10 => "unavailable",
            11 => "internal",
            _ => "host_error",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VmError {
    Trap(TrapCode),
    Host(HostError),
    FuelExhausted,
    HeapExhausted,
    CallDepthExceeded,
    Unsupported(&'static str),
    NoEntry,
    BadEntrySignature,
    InvalidModule,
}

impl VmError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Trap(code) => code.name(),
            Self::Host(error) => error.name(),
            Self::FuelExhausted => "fuel_exhausted",
            Self::HeapExhausted => "heap_exhausted",
            Self::CallDepthExceeded => "stack_overflow",
            Self::Unsupported(_) => "unsupported",
            Self::NoEntry => "no_entry",
            Self::BadEntrySignature => "bad_entry_signature",
            Self::InvalidModule => "invalid_module",
        }
    }
}
