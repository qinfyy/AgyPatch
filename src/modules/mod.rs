use std::collections::HashMap;
use anyhow::Result;
use crate::patcher::CodePatcher;

mod gateway;
mod login;

pub use gateway::Gateway;
pub use login::Login;

#[derive(Default)]
pub struct ModuleManager {
    modules: HashMap<ModuleType, Box<dyn AgyModule>>,
}
unsafe impl Sync for ModuleManager {}
unsafe impl Send for ModuleManager {}

impl ModuleManager {
    pub unsafe fn enable(&mut self, module: impl AgyModule + 'static) -> Result<()> {
        let mut boxed_module = Box::new(module);
        anyhow::ensure!(
            !self.modules.contains_key(&boxed_module.get_module_type()),
            "Module is already enabled"
        );
        boxed_module.init()?;
        self.modules
            .insert(boxed_module.get_module_type(), boxed_module);
        Ok(())
    }

    #[allow(dead_code)]
    pub unsafe fn disable(&mut self, module_type: ModuleType) -> Result<()> {
        let module = self.modules.remove(&module_type);
        if let Some(mut module) = module {
            module.as_mut().de_init()?;
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Hash, PartialEq, Eq)]
pub enum ModuleType {
    Gateway,
    Login,
}

pub trait AgyModule {
    unsafe fn init(&mut self) -> Result<()>;
    unsafe fn de_init(&mut self) -> Result<()>;
    fn get_module_type(&self) -> ModuleType;
}

pub struct AgyContext<T> {
    pub module_name: &'static str,
    pub patches: Vec<CodePatcher>,
    _phantom: std::marker::PhantomData<T>,
}

impl<T> AgyContext<T> {
    pub const fn new(module_name: &'static str) -> Self {
        Self {
            module_name,
            patches: Vec::new(),
            _phantom: std::marker::PhantomData,
        }
    }
}
