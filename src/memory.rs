//! Bounds-checked linear memory.

use crate::error::{TrapCode, VmError};
use alloc::vec::Vec;

pub const PAGE_SIZE: usize = 4096;

pub struct LinearMemory {
    bytes: Vec<u8>,
    max_pages: u32,
}

impl LinearMemory {
    pub fn new(initial_pages: u32, max_pages: u32) -> Result<Self, VmError> {
        if initial_pages > max_pages {
            return Err(VmError::InvalidModule);
        }
        let size = initial_pages as usize * PAGE_SIZE;
        Ok(Self {
            bytes: alloc::vec![0; size],
            max_pages,
        })
    }

    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    pub fn grow(&mut self, delta_bytes: usize) -> i32 {
        let old_size = self.bytes.len();
        let needed = match old_size.checked_add(delta_bytes) {
            Some(value) => value,
            None => return -1,
        };
        let pages = needed.div_ceil(PAGE_SIZE);
        if pages > self.max_pages as usize {
            return -1;
        }
        let target = pages * PAGE_SIZE;
        if target > self.bytes.len() {
            self.bytes.resize(target, 0);
        }
        old_size as i32
    }

    pub fn read(&self, address: u64, length: usize) -> Result<&[u8], VmError> {
        let start =
            usize::try_from(address).map_err(|_| VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let end = start
            .checked_add(length)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        self.bytes
            .get(start..end)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))
    }

    pub fn write(&mut self, address: u64, data: &[u8]) -> Result<(), VmError> {
        let start =
            usize::try_from(address).map_err(|_| VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let end = start
            .checked_add(data.len())
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let destination = self
            .bytes
            .get_mut(start..end)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        destination.copy_from_slice(data);
        Ok(())
    }

    pub fn read_u8(&self, address: u64) -> Result<u8, VmError> {
        Ok(self.read(address, 1)?[0])
    }

    pub fn read_u16(&self, address: u64) -> Result<u16, VmError> {
        let bytes = self.read(address, 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, VmError> {
        let bytes = self.read(address, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn read_u64(&self, address: u64) -> Result<u64, VmError> {
        let bytes = self.read(address, 8)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn write_u8(&mut self, address: u64, value: u8) -> Result<(), VmError> {
        self.write(address, &[value])
    }

    pub fn write_u16(&mut self, address: u64, value: u16) -> Result<(), VmError> {
        self.write(address, &value.to_le_bytes())
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), VmError> {
        self.write(address, &value.to_le_bytes())
    }

    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), VmError> {
        self.write(address, &value.to_le_bytes())
    }

    pub fn copy(&mut self, destination: u64, source: u64, length: usize) -> Result<(), VmError> {
        let start =
            usize::try_from(source).map_err(|_| VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let end = start
            .checked_add(length)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let target = usize::try_from(destination)
            .map_err(|_| VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let target_end = target
            .checked_add(length)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        if end > self.bytes.len() || target_end > self.bytes.len() {
            return Err(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS));
        }
        // `copy_within` has memmove semantics, so overlapping ranges are safe.
        self.bytes.copy_within(start..end, target);
        Ok(())
    }

    pub fn fill(&mut self, destination: u64, value: u8, length: usize) -> Result<(), VmError> {
        let start = usize::try_from(destination)
            .map_err(|_| VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let end = start
            .checked_add(length)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        let range = self
            .bytes
            .get_mut(start..end)
            .ok_or(VmError::Trap(TrapCode::MEMORY_OUT_OF_BOUNDS))?;
        range.fill(value);
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}
