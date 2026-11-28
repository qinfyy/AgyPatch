use std::{ffi::c_void, ptr, slice};
use anyhow::{ensure, Context, Result};
use windows::Win32::System::{
    Diagnostics::Debug::FlushInstructionCache,
    Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS},
    Threading::GetCurrentProcess,
};

use crate::suspended_thread::SuspendedThreads;

pub struct CodePatcher {
    address: usize,
    original: Vec<u8>,
}

impl CodePatcher {
    pub unsafe fn apply(address: usize, replacement: &[u8]) -> Result<Self> {
        ensure!(!replacement.is_empty(), "Empty code patch");
        let frozen = match SuspendedThreads::suspend_others() {
            Ok(guard) => Some(guard),
            Err(error) => {
                crate::console::log!("[patch] thread freeze skipped: {error:#}");
                None
            }
        };
        let original = slice::from_raw_parts(address as *const u8, replacement.len()).to_vec();
        write_code(address, replacement).context("Cannot apply code patch")?;
        drop(frozen);
        Ok(Self { address, original })
    }

    pub unsafe fn restore(&mut self) -> Result<()> {
        if self.original.is_empty() {
            return Ok(());
        }
        let original = std::mem::take(&mut self.original);
        write_code(self.address, &original).context("Cannot restore code patch")
    }
}

impl Drop for CodePatcher {
    fn drop(&mut self) {
        if let Err(error) = unsafe { self.restore() } {
            crate::console::log!("[patch] restore failed: {error:#}");
        }
    }
}

unsafe fn write_code(address: usize, bytes: &[u8]) -> Result<()> {
    let mut protection = PAGE_PROTECTION_FLAGS(0);
    VirtualProtect(
        address as *const c_void,
        bytes.len(),
        PAGE_EXECUTE_READWRITE,
        &mut protection,
    )
    .with_context(|| format!("VirtualProtect failed at {address:#x}"))?;
    ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
    FlushInstructionCache(
        GetCurrentProcess(),
        Some(address as *const c_void),
        bytes.len(),
    )
    .with_context(|| format!("FlushInstructionCache failed at {address:#x}"))?;
    VirtualProtect(
        address as *const c_void,
        bytes.len(),
        protection,
        &mut protection,
    )
    .with_context(|| format!("VirtualProtect restore failed at {address:#x}"))?;
    Ok(())
}
