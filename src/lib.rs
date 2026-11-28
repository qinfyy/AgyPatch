#![feature(portable_simd)]

use std::sync::Mutex;
use anyhow::Result;
use windows::Win32::{Foundation::HINSTANCE, System::SystemServices::DLL_PROCESS_ATTACH};

mod console;
mod modules;
mod patcher;
mod proxy;
mod suspended_thread;
mod util;

use modules::{AgyContext, Login, ModuleManager};

const HOST_MODULE: &str = "language_server.exe";

static MODULE_MANAGER: Mutex<Option<ModuleManager>> = Mutex::new(None);

unsafe fn initialize() -> Result<()> {
    proxy::warm_up();
    #[cfg(debug_assertions)]
    if let Err(error) = console::attach() {
        console::log!("[console] initialization failed: {error:#}");
    }
    console::log!("AgyPatch - Antigravity login patch");
    console::log!("Bypasses the ineligible-tier early return in authclient.ValidateAndOnboardAccount");

    let mut manager = ModuleManager::default();
    manager.enable(AgyContext::<Login>::new(HOST_MODULE))?;
    *MODULE_MANAGER
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(manager);
    console::log!("[patch] {HOST_MODULE} login patch applied");
    Ok(())
}

#[no_mangle]
#[allow(non_snake_case)]
unsafe extern "system" fn DllMain(_: HINSTANCE, reason: u32, _: *mut ()) -> bool {
    if reason == DLL_PROCESS_ATTACH {
        // Never patch code from the loader lock; run on our own thread.
        let _ = std::thread::Builder::new()
            .name("AgyPatch".into())
            .spawn(|| {
                if let Err(error) = initialize() {
                    console::log!("[patch] initialization failed: {error:#}");
                }
            });
    }
    true
}
