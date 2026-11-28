use anyhow::{ensure, Context, Result};
use super::{AgyContext, AgyModule, ModuleType};
use crate::{
    patcher::CodePatcher,
    util::{self, CallSite},
};

const VALIDATE_CALLS: &[CallSite] = &[
    CallSite {
        pattern: "45 31 C9 E8 ?? ?? ?? ?? 48 85 DB 75 ?? 80 78 08 00",
        offset: 3,
    },
    CallSite {
        pattern: "45 31 C9 E8 ?? ?? ?? ?? 48 85 DB 75 ?? 80 78 08",
        offset: 3,
    },
];

// `test rax, rax; jne rel32`
const REJECT_BRANCH: &str = "48 85 C0 0F 85 ?? ?? ?? ??";
const REJECT_BRANCH_LEN: usize = 9;

const DENIAL_BLOCK: [u8; 4] = [0x48, 0x89, 0x8C, 0x24];

// `jne rel32` 替换为 6 个 NOP
const JNE_LEN: usize = 6;
const FALL_THROUGH: [u8; JNE_LEN] = [0x90; JNE_LEN];

pub struct Login;

impl AgyModule for AgyContext<Login> {
    unsafe fn init(&mut self) -> Result<()> {
        let function = util::scan_call(self.module_name, "authclient.ValidateAndOnboardAccount", VALIDATE_CALLS)?;
        let ranges = util::executable_ranges(self.module_name)?;
        let range = ranges.iter().find(|range| range.contains(&function))
            .context("Login function is outside readable executable sections")?;
        let end = range.end.min(function.saturating_add(0x2000)); // 搜索窗口
        let branch = find_reject_branch(function, end)?;
        self.patches
            .push(CodePatcher::apply(branch, &FALL_THROUGH)?);
        crate::console::log!("[login] authclient.ValidateAndOnboardAccount: rejected-tier branch disabled at {branch:#x}");
        Ok(())
    }

    unsafe fn de_init(&mut self) -> Result<()> {
        self.patches.clear();
        Ok(())
    }

    fn get_module_type(&self) -> ModuleType {
        ModuleType::Login
    }
}

unsafe fn find_reject_branch(origin: usize, end: usize) -> Result<usize> {
    ensure!(end > origin, "Empty login function window at {origin:#x}");
    // Borrow the live executable range; only match offsets are allocated.
    let code = std::slice::from_raw_parts(origin as *const u8, end - origin);
    let mut found = None;
    for offset in util::find_bytes(code, REJECT_BRANCH)? {
        let site = origin + offset;
        let displacement = std::ptr::read_unaligned((site + 5) as *const i32);
        let Some(target) = (site + REJECT_BRANCH_LEN).checked_add_signed(displacement as isize)
        else {
            continue;
        };
        if target <= site || !target.checked_add(DENIAL_BLOCK.len()).is_some_and(|limit| limit <= end) {
            continue;
        }
        if std::ptr::read_unaligned(target as *const [u8; 4]) != DENIAL_BLOCK {
            continue;
        }
        ensure!(
            found.is_none(),
            "Ambiguous ineligible-tier branch: {found:?} and {:#x}",
            site + 3
        );
        found = Some(site + 3);
    }
    found.with_context(|| format!("No ineligible-tier branch found in {origin:#x}"))
}
