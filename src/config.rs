use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use windows::Win32::{Foundation::HMODULE, System::LibraryLoader::GetModuleFileNameW};

#[derive(Deserialize, Serialize)]
#[serde(rename = "AgyPatch", default, deny_unknown_fields)]
pub struct Config {
    #[serde(rename = "Login")]
    pub login: bool,
    #[serde(rename = "Gateway")]
    pub gateway: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { login: true, gateway: false }
    }
}

impl Config {
    pub unsafe fn load(module: HMODULE) -> Result<Self> {
        ensure!(module.0 != 0, "Missing patch DLL handle");
        let mut buffer = vec![0u16; 260];
        let dll = loop {
            let length = GetModuleFileNameW(module, &mut buffer) as usize;
            if length == 0 {
                return Err(windows::core::Error::from_win32()).context("Cannot locate the patch DLL");
            }
            if length < buffer.len() {
                break PathBuf::from(OsString::from_wide(&buffer[..length]));
            }
            ensure!(buffer.len() < 32768, "Patch DLL path is too long");
            buffer.resize((buffer.len() * 2).min(32768), 0);
        };
        let path = dll.parent().context("Cannot locate the patch DLL directory")?.join("AgyPatch.xml");
        let exists = path.try_exists().with_context(|| format!("Cannot access {}", path.display()))?;
        let config = if exists {
            let source = std::fs::read_to_string(&path)
                .with_context(|| format!("Cannot read {}", path.display()))?;
            quick_xml::de::from_str(&source)
                .with_context(|| format!("Cannot deserialize {}", path.display()))?
        } else {
            let config = Self::default();
            let mut source = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
            let mut serializer = quick_xml::se::Serializer::new(&mut source);
            serializer.indent(' ', 4);
            config.serialize(serializer).context("Cannot serialize default configuration")?;
            source.push('\n');
            std::fs::write(&path, source).with_context(|| format!("Cannot write {}", path.display()))?;
            config
        };
        crate::console::log!("[config] {}: Login={}, Gateway={}", path.display(), config.login, config.gateway);
        Ok(config)
    }
}
