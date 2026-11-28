use std::{
    ffi::c_void,
    marker::PhantomData,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};

use anyhow::{ensure, Context, Result};
use windows::{
    core::s,
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE, WAIT_OBJECT_0},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD,
                THREADENTRY32,
            },
            LibraryLoader::{GetModuleHandleA, GetProcAddress},
            Threading::{
                GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread,
                WaitForSingleObject, THREAD_SUSPEND_RESUME, THREAD_SYNCHRONIZE,
            },
        },
    },
};

type LockLoader = unsafe extern "system" fn(u32, *mut u32, *mut usize) -> i32;
type UnlockLoader = unsafe extern "system" fn(u32, usize) -> i32;

pub struct SuspendedThreads {
    threads: Vec<OwnedHandle>,
    suspended: usize,
    unlock_loader: UnlockLoader,
    loader_cookie: usize,
    _thread_bound: PhantomData<*mut ()>,
}

impl SuspendedThreads {
    pub unsafe fn suspend_others() -> Result<Self> {
        let ntdll = GetModuleHandleA(s!("ntdll.dll"))?;
        let lock_loader: LockLoader = std::mem::transmute(
            GetProcAddress(ntdll, s!("LdrLockLoaderLock"))
                .context("Cannot find LdrLockLoaderLock")?,
        );
        let unlock_loader: UnlockLoader = std::mem::transmute(
            GetProcAddress(ntdll, s!("LdrUnlockLoaderLock"))
                .context("Cannot find LdrUnlockLoaderLock")?,
        );
        let mut disposition = 0;
        let mut loader_cookie = 0;
        // Finish DLL initialization before freezing its loader thread; block new loader work.
        let status = lock_loader(0, &mut disposition, &mut loader_cookie);
        ensure!(status >= 0, "Cannot acquire loader lock: {status:#x}");
        let mut guard = Self {
            threads: Vec::new(),
            suspended: 0,
            unlock_loader,
            loader_cookie,
            _thread_bound: PhantomData,
        };
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)
            .context("Cannot snapshot process threads")?;
        let snapshot = OwnedHandle::from_raw_handle(snapshot.0 as *mut c_void);
        let snapshot_handle = HANDLE(snapshot.as_raw_handle() as isize);
        let process_id = GetCurrentProcessId();
        let current_thread_id = GetCurrentThreadId();
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        Thread32First(snapshot_handle, &mut entry).context("Cannot enumerate process threads")?;
        loop {
            if entry.th32OwnerProcessID == process_id && entry.th32ThreadID != current_thread_id {
                match OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_SYNCHRONIZE,
                    false,
                    entry.th32ThreadID,
                ) {
                    Ok(handle) => guard
                        .threads
                        .push(OwnedHandle::from_raw_handle(handle.0 as *mut c_void)),
                    Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
                    Err(error) => return Err(error).context("Cannot open process thread"),
                }
            }
            if let Err(error) = Thread32Next(snapshot_handle, &mut entry) {
                ensure!(
                    error.code() == ERROR_NO_MORE_FILES.to_hresult(),
                    "Cannot enumerate process threads: {error}"
                );
                break;
            }
        }
        // Open handles and allocate the list before any other thread is suspended.
        for thread in &guard.threads {
            let handle = HANDLE(thread.as_raw_handle() as isize);
            if SuspendThread(handle) == u32::MAX {
                let error = windows::core::Error::from_win32();
                if WaitForSingleObject(handle, 0) != WAIT_OBJECT_0 {
                    return Err(error).context("Cannot suspend process thread");
                }
            }
            guard.suspended += 1;
        }
        Ok(guard)
    }
}

impl Drop for SuspendedThreads {
    fn drop(&mut self) {
        unsafe {
            // Undo exactly our own suspend count, including on initialization errors or panic.
            for thread in self.threads[..self.suspended].iter().rev() {
                let _ = ResumeThread(HANDLE(thread.as_raw_handle() as isize));
            }
            (self.unlock_loader)(0, self.loader_cookie);
        }
    }
}
