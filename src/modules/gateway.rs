use anyhow::{ensure, Result};
use super::{AgyContext, AgyModule, ModuleType};
use crate::{patcher::CodePatcher, util};

const MODEL_ID_MAPPING: &str = "E8 ?? ?? ?? ?? 84 DB 74 ?? 48 8B 08 48 8B 58 08 EB ?? 48 8B 9C 24 ?? ?? ?? ?? 48 8B 8C 24 ?? ?? ?? ?? 48 89 9C 24 ?? ?? ?? ?? 48 89 8C 24 ?? ?? ?? ?? 48 8D 05 ?? ?? ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 8C 24 ?? ?? ?? ?? 48 89 88 ?? ?? ?? ??";

pub struct Gateway;

impl AgyModule for AgyContext<Gateway> {
    unsafe fn init(&mut self) -> Result<()> {
        let sites = util::scan(self.module_name, MODEL_ID_MAPPING)?;
        ensure!(sites.len() == 1, "Expected one GatewayModelDetails ID mapping, found {}", sites.len());
        let branch = sites[0] + 7;
        // JE -> JMP，跳过模型别名转换
        self.patches.push(CodePatcher::apply(branch, &[0xEB])?);
        crate::console::log!("[gateway] GatewayModelDetails: original modelId preserved at {branch:#x}");
        Ok(())
    }

    unsafe fn de_init(&mut self) -> Result<()> {
        self.patches.clear();
        Ok(())
    }

    fn get_module_type(&self) -> ModuleType {
        ModuleType::Gateway
    }
}
