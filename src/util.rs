use core::iter::once;
use std::{
    ffi::{c_void, OsStr},
    ops::Range,
    os::windows::ffi::OsStrExt,
    simd::{cmp::SimdPartialEq, Simd},
    time::Instant,
};

use anyhow::{ensure, Context, Result};
use windows::{
    core::PCWSTR,
    Win32::System::{
        Diagnostics::Debug::{
            IMAGE_NT_HEADERS64 as IMAGE_NT_HEADERS, IMAGE_NT_OPTIONAL_HDR64_MAGIC,
            IMAGE_SCN_MEM_EXECUTE, IMAGE_SECTION_HEADER,
        },
        LibraryLoader::GetModuleHandleW,
        Memory::{
            VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_EXECUTE_READ,
            PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_PROTECTION_FLAGS,
        },
        SystemServices::{IMAGE_DOS_HEADER, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE},
    },
};

pub fn wide_str(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(once(0)).collect()
}

pub fn find_bytes(bytes: &[u8], pattern: &str) -> Result<Vec<usize>> {
    let mut matches = Vec::new();
    let mut cursor = 0;
    while let Some(found) = find_pattern(&bytes[cursor..], pattern)? {
        let offset = cursor + found;
        matches.push(offset);
        cursor = offset + 1;
    }
    Ok(matches)
}

pub unsafe fn scan(module: &str, pattern: &str) -> Result<Vec<usize>> {
    let mut matches = Vec::new();
    for range in executable_ranges(module)? {
        // Borrow executable memory in place; never copy the module or code sections.
        let bytes = std::slice::from_raw_parts(range.start as *const u8, range.len());
        let mut search = 0;
        while let Some(found) = find_pattern(&bytes[search..], pattern)? {
            let offset = search + found;
            matches.push(range.start + offset);
            search = offset + 1;
        }
    }
    Ok(matches)
}

fn find_pattern(bytes: &[u8], pattern: &str) -> Result<Option<usize>> {
    const LANES: usize = 32;
    let pattern = pattern
        .split_ascii_whitespace()
        .map(|byte| match byte {
            "?" | "??" => Ok(None),
            _ => u8::from_str_radix(byte, 16).map(Some),
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let length = pattern.len();
    ensure!(length != 0, "Scan pattern cannot be empty");
    if bytes.len() < length {
        return Ok(None);
    }
    let Some(first) = pattern
        .iter()
        .enumerate()
        .find_map(|(index, &byte)| byte.map(|byte| (index, byte)))
    else {
        return Ok(Some(0));
    };
    let second = pattern
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, &byte)| {
            byte.filter(|&byte| byte != first.1)
                .map(|byte| (index, byte))
        })
        .unwrap_or(first);
    let first_value = Simd::<u8, LANES>::splat(first.1);
    let second_value = Simd::<u8, LANES>::splat(second.1);
    let candidate_count = bytes.len() - length + 1;
    let matches = |offset: usize| {
        pattern
            .iter()
            .enumerate()
            .all(|(index, &byte)| byte.is_none_or(|byte| bytes[offset + index] == byte))
    };
    let mut position = 0;
    // Filter 32 candidate positions at a time without copying the executable section.
    while candidate_count - position >= LANES {
        let mut candidates =
            Simd::<u8, LANES>::from_slice(&bytes[position + first.0..]).simd_eq(first_value);
        if second.0 != first.0 {
            candidates &=
                Simd::<u8, LANES>::from_slice(&bytes[position + second.0..]).simd_eq(second_value);
        }
        let mut mask = candidates.to_bitmask();
        while mask != 0 {
            let candidate = position + mask.trailing_zeros() as usize;
            if matches(candidate) {
                return Ok(Some(candidate));
            }
            mask &= mask - 1;
        }
        position += LANES;
    }
    Ok((position..candidate_count).find(|&offset| matches(offset)))
}

pub struct CallSite {
    pub pattern: &'static str,
    pub offset: usize,
}

// Resolve E8 rel32 operands instead of depending on function prologues or fixed RVAs.
pub unsafe fn scan_call(module: &str, name: &str, signatures: &[CallSite]) -> Result<usize> {
    let started = Instant::now();
    let ranges = executable_ranges(module)?;
    let scanned_bytes: usize = ranges.iter().map(Range::len).sum();
    let mut target = None;
    let mut hits = 0;
    for signature in signatures {
        ensure!(
            signature
                .offset
                .checked_add(5)
                .is_some_and(|end| { end <= signature.pattern.split_ascii_whitespace().count() }),
            "Invalid call offset for {name}"
        );
        for found in scan(module, signature.pattern)? {
            let call = found + signature.offset;
            ensure!(*(call as *const u8) == 0xE8, "Invalid E8 call for {name}");
            let displacement = std::ptr::read_unaligned((call + 1) as *const i32);
            let address = (call + 5)
                .checked_add_signed(displacement as isize)
                .context("E8 target address overflow")?;
            ensure!(
                ranges.iter().any(|range| range.contains(&address)),
                "{name} target is outside readable executable sections"
            );
            ensure!(
                target.is_none_or(|previous| previous == address),
                "Ambiguous call targets for {name}"
            );
            target = Some(address);
            hits += 1;
        }
    }
    let address =
        target.with_context(|| format!("No E8 call sites found for {name} in {module}"))?;
    crate::console::log!(
        "[Scan] {name}: {address:#x} ({hits} call sites, {:.1} MiB executable memory, {} ms)",
        scanned_bytes as f64 / (1024.0 * 1024.0),
        started.elapsed().as_millis()
    );
    Ok(address)
}

pub(crate) unsafe fn executable_ranges(module: &str) -> Result<Vec<Range<usize>>> {
    let module_name = wide_str(module);
    let handle = GetModuleHandleW(PCWSTR::from_raw(module_name.as_ptr()))
        .with_context(|| format!("Module {module} is not loaded"))?;
    let base = handle.0 as usize;
    let dos = &*(base as *const IMAGE_DOS_HEADER);
    ensure!(
        dos.e_magic == IMAGE_DOS_SIGNATURE && dos.e_lfanew > 0,
        "Invalid DOS header in {module}"
    );
    let nt = &*((base + dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS);
    ensure!(
        nt.Signature == IMAGE_NT_SIGNATURE
            && nt.OptionalHeader.Magic == IMAGE_NT_OPTIONAL_HDR64_MAGIC,
        "Invalid PE64 header in {module}"
    );
    let image_size = nt.OptionalHeader.SizeOfImage as usize;
    let section_table = std::ptr::addr_of!(nt.OptionalHeader) as usize
        + nt.FileHeader.SizeOfOptionalHeader as usize;
    let sections = std::slice::from_raw_parts(
        section_table as *const IMAGE_SECTION_HEADER,
        nt.FileHeader.NumberOfSections as usize,
    );
    let mut ranges = Vec::new();
    for section in sections {
        if (section.Characteristics & IMAGE_SCN_MEM_EXECUTE).0 == 0 {
            continue;
        }
        let start = section.VirtualAddress as usize;
        let virtual_size = section.Misc.VirtualSize as usize;
        let size = if virtual_size == 0 {
            section.SizeOfRawData as usize
        } else {
            virtual_size
        };
        ensure!(start < image_size, "Invalid executable section in {module}");
        let end = start.saturating_add(size).min(image_size);
        collect_readable_ranges(base + start..base + end, &mut ranges)?;
    }
    ensure!(
        !ranges.is_empty(),
        "No readable executable sections in {module}"
    );
    Ok(ranges)
}

unsafe fn collect_readable_ranges(
    range: Range<usize>,
    ranges: &mut Vec<Range<usize>>,
) -> Result<()> {
    let mut cursor = range.start;
    while cursor < range.end {
        let mut info = MEMORY_BASIC_INFORMATION::default();
        ensure!(
            VirtualQuery(
                Some(cursor as *const c_void),
                &mut info,
                std::mem::size_of_val(&info)
            ) != 0,
            "VirtualQuery failed at {cursor:#x}"
        );
        let end = (info.BaseAddress as usize + info.RegionSize).min(range.end);
        ensure!(end > cursor, "Invalid memory region at {cursor:#x}");
        let protection = PAGE_PROTECTION_FLAGS(info.Protect.0 & 0xFF);
        let executable = matches!(
            protection,
            PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
        );
        if info.State == MEM_COMMIT && info.Protect.0 & PAGE_GUARD.0 == 0 && executable {
            if let Some(previous) = ranges.last_mut().filter(|previous| previous.end == cursor) {
                previous.end = end;
            } else {
                ranges.push(cursor..end);
            }
        }
        cursor = end;
    }
    Ok(())
}
