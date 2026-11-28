#[cfg(debug_assertions)]
use std::{
    fmt::Arguments,
    fs::{File, OpenOptions},
    io::Write,
    sync::{Mutex, OnceLock},
    time::Duration,
};

#[cfg(debug_assertions)]
use anyhow::{bail, Context, Result};
#[cfg(debug_assertions)]
use windows::{
    core::{w, PCWSTR},
    Win32::{
        System::{
            Console::{
                AllocConsole, FreeConsole, GetConsoleMode, GetConsoleWindow, GetStdHandle,
                SetConsoleOutputCP, SetConsoleTitleW, SetStdHandle, CONSOLE_MODE, STD_ERROR_HANDLE,
                STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
            },
            Diagnostics::Debug::OutputDebugStringW,
        },
        UI::WindowsAndMessaging::{
            IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOP,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNORMAL, SW_SHOW,
        },
    },
};

#[cfg(debug_assertions)]
static OUTPUT: OnceLock<Mutex<File>> = OnceLock::new();

#[cfg(debug_assertions)]
pub unsafe fn attach() -> Result<()> {
    if GetConsoleWindow().0 == 0 {
        // FreeConsole/AllocConsole must not replace Electron's IPC pipes.
        let handles = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|kind| {
            let handle = GetStdHandle(kind).ok().filter(|&handle| {
                GetConsoleMode(handle, &mut CONSOLE_MODE::default()).is_err()
            });
            (kind, handle)
        });
        let allocated = (|| -> Result<()> {
            if AllocConsole().is_err() {
                // CREATE_NO_WINDOW can leave a console association without an HWND.
                FreeConsole().context("Cannot detach the windowless console")?;
                AllocConsole().context("Cannot allocate a visible console")?;
            }
            Ok(())
        })();
        for (kind, handle) in handles {
            if let Some(handle) = handle {
                SetStdHandle(kind, handle).context("Cannot restore the host standard handle")?;
            }
        }
        allocated?;
    }

    SetConsoleTitleW(w!("agyPatch"))?;
    SetConsoleOutputCP(65001)?;
    let output = OpenOptions::new()
        .write(true)
        .open("CONOUT$")
        .context("Cannot open the console output buffer")?;
    let _ = OUTPUT.set(Mutex::new(output));

    for _ in 0..20 {
        let window = GetConsoleWindow();
        if window.0 != 0 {
            let _ = SetWindowPos(
                window, HWND_TOP, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            // The first ShowWindow call can consume STARTUPINFO's SW_HIDE.
            let _ = ShowWindow(window, SW_SHOWNORMAL);
            let _ = ShowWindow(window, SW_SHOW);
            if IsWindowVisible(window).as_bool() {
                let _ = SetForegroundWindow(window);
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    bail!("The console has no visible window after allocation")
}

#[cfg(debug_assertions)]
pub fn write(message: Arguments<'_>) {
    if let Some(output) = OUTPUT.get() {
        let mut output = output.lock().unwrap_or_else(|error| error.into_inner());
        let _ = writeln!(output, "{message}\r");
    } else {
        let message: Vec<u16> = format!("{message}\n\0").encode_utf16().collect();
        unsafe { OutputDebugStringW(PCWSTR(message.as_ptr())) };
    }
}

#[cfg(not(debug_assertions))]
pub fn write(_: std::fmt::Arguments<'_>) {}

macro_rules! log {
    ($($arg:tt)*) => { $crate::console::write(format_args!($($arg)*)) };
}
pub(crate) use log;
