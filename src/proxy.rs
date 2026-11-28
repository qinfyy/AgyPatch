use std::{
    arch::naked_asm,
    ffi::c_void,
    sync::{
        atomic::{AtomicPtr, Ordering},
        OnceLock,
    },
};
use windows::{
    core::{PCSTR, PCWSTR},
    Win32::{
        Foundation::{HMODULE, MAX_PATH},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH},
            SystemInformation::GetSystemDirectoryW,
        },
    },
};

static DBGHELP: OnceLock<Option<HMODULE>> = OnceLock::new();

pub fn warm_up() {
    let mut resolved = 0;
    for &(name, slot) in DBGHELP_EXPORTS {
        if let Some(address) = unsafe { resolve_export(name.as_ptr()) } {
            slot.store(address, Ordering::Release);
            resolved += 1;
        }
    }
    if resolved != DBGHELP_EXPORTS.len() {
        crate::console::log!("[proxy] dbghelp.dll: resolved {resolved} of {} exports", DBGHELP_EXPORTS.len());
    }
}

unsafe fn resolve_export(name: *const u8) -> Option<*mut c_void> {
    let module = DBGHELP.get_or_init(|| load_system_dll("dbghelp.dll")).as_ref()?;
    GetProcAddress(*module, PCSTR(name)).map(|address| address as *mut c_void)
}

unsafe extern "system" fn resolve_lazy(name: *const u8, slot: &AtomicPtr<c_void>) -> *mut c_void {
    let Some(address) = resolve_export(name) else {
        // An unknown signature cannot return a fabricated status safely.
        std::process::abort();
    };
    slot.store(address, Ordering::Release);
    address
}

// The slow path preserves all Windows x64 argument registers and the caller's stack.
#[unsafe(naked)]
unsafe extern "system" fn resolve_trampoline() {
    naked_asm!(
        ".seh_proc {trampoline}",
        "sub rsp, 0x88",
        ".seh_stackalloc 0x88",
        ".seh_endprologue",
        "mov [rsp + 0x20], rcx",
        "mov [rsp + 0x28], rdx",
        "mov [rsp + 0x30], r8",
        "mov [rsp + 0x38], r9",
        "movdqu [rsp + 0x40], xmm0",
        "movdqu [rsp + 0x50], xmm1",
        "movdqu [rsp + 0x60], xmm2",
        "movdqu [rsp + 0x70], xmm3",
        "mov rcx, r11",
        "mov rdx, r10",
        "call {resolve}",
        "mov r11, rax",
        "mov rcx, [rsp + 0x20]",
        "mov rdx, [rsp + 0x28]",
        "mov r8, [rsp + 0x30]",
        "mov r9, [rsp + 0x38]",
        "movdqu xmm0, [rsp + 0x40]",
        "movdqu xmm1, [rsp + 0x50]",
        "movdqu xmm2, [rsp + 0x60]",
        "movdqu xmm3, [rsp + 0x70]",
        "add rsp, 0x88",
        "jmp r11",
        ".seh_endproc",
        trampoline = sym resolve_trampoline,
        resolve = sym resolve_lazy,
    );
}

unsafe fn load_system_dll(name: &str) -> Option<HMODULE> {
    let mut buffer = [0u16; MAX_PATH as usize];
    let length = GetSystemDirectoryW(Some(&mut buffer)) as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let mut path: Vec<u16> = buffer[..length].to_vec();
    path.extend(format!("\\{name}\0").encode_utf16());
    LoadLibraryExW(PCWSTR(path.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()
}

macro_rules! forward_exports {
    ($($symbol:ident),* $(,)?) => {
        const DBGHELP_EXPORTS: &[(&[u8], &AtomicPtr<c_void>)] = &[
            $(($symbol::NAME, &$symbol::ORIGINAL)),*
        ];

        $(
            #[allow(non_snake_case)]
            mod $symbol {
                use super::*;

                pub(super) static NAME: &[u8] = concat!(stringify!($symbol), "\0").as_bytes();
                pub(super) static ORIGINAL: AtomicPtr<c_void> = AtomicPtr::new(resolve as *mut c_void);

                #[unsafe(naked)]
                unsafe extern "system" fn resolve() {
                    naked_asm!(
                        "lea r10, [rip + {slot}]",
                        "mov r11, [rip + {name}]",
                        "jmp {trampoline}",
                        slot = sym ORIGINAL,
                        name = sym NAME,
                        trampoline = sym resolve_trampoline,
                    );
                }
            }

            #[unsafe(naked)]
            #[no_mangle]
            #[allow(non_snake_case)]
            pub unsafe extern "system" fn $symbol() {
                naked_asm!(
                    "jmp qword ptr [rip + {slot}]",
                    slot = sym $symbol::ORIGINAL,
                );
            }
        )*
    };
}

forward_exports!(
    DbgHelpCreateUserDump,
    DbgHelpCreateUserDumpW,
    EnumDirTree,
    EnumDirTreeW,
    EnumerateLoadedModules,
    EnumerateLoadedModules64,
    EnumerateLoadedModulesEx,
    EnumerateLoadedModulesExW,
    EnumerateLoadedModulesW64,
    ExtensionApiVersion,
    FindDebugInfoFile,
    FindDebugInfoFileEx,
    FindDebugInfoFileExW,
    FindExecutableImage,
    FindExecutableImageEx,
    FindExecutableImageExW,
    FindFileInPath,
    FindFileInSearchPath,
    GetSymLoadError,
    GetTimestampForLoadedLibrary,
    ImageDirectoryEntryToData,
    ImageDirectoryEntryToDataEx,
    ImagehlpApiVersion,
    ImagehlpApiVersionEx,
    ImageNtHeader,
    ImageRvaToSection,
    ImageRvaToVa,
    MakeSureDirectoryPathExists,
    MiniDumpReadDumpStream,
    MiniDumpWriteDump,
    RangeMapAddPeImageSections,
    RangeMapCreate,
    RangeMapFree,
    RangeMapRead,
    RangeMapRemove,
    RangeMapWrite,
    RemoveInvalidModuleList,
    ReportSymbolLoadSummary,
    SearchTreeForFile,
    SearchTreeForFileW,
    SetCheckUserInterruptShared,
    SetSymLoadError,
    StackWalk,
    StackWalk64,
    StackWalkEx,
    SymAddrIncludeInlineTrace,
    SymAddSourceStream,
    SymAddSourceStreamA,
    SymAddSourceStreamW,
    SymAddSymbol,
    SymAddSymbolW,
    SymAllocDiaString,
    SymCleanup,
    SymCompareInlineTrace,
    SymDeleteSymbol,
    SymDeleteSymbolW,
    SymEnumerateModules,
    SymEnumerateModules64,
    SymEnumerateModulesW64,
    SymEnumerateSymbols,
    SymEnumerateSymbols64,
    SymEnumerateSymbolsW,
    SymEnumerateSymbolsW64,
    SymEnumLines,
    SymEnumLinesW,
    SymEnumProcesses,
    SymEnumSourceFiles,
    SymEnumSourceFilesW,
    SymEnumSourceFileTokens,
    SymEnumSourceLines,
    SymEnumSourceLinesW,
    SymEnumSym,
    SymEnumSymbols,
    SymEnumSymbolsEx,
    SymEnumSymbolsExW,
    SymEnumSymbolsForAddr,
    SymEnumSymbolsForAddrW,
    SymEnumSymbolsW,
    SymEnumTypes,
    SymEnumTypesByName,
    SymEnumTypesByNameW,
    SymEnumTypesW,
    SymFindDebugInfoFile,
    SymFindDebugInfoFileW,
    SymFindExecutableImage,
    SymFindExecutableImageW,
    SymFindFileInPath,
    SymFindFileInPathW,
    SymFreeDiaString,
    SymFromAddr,
    SymFromAddrW,
    SymFromIndex,
    SymFromIndexW,
    SymFromInlineContext,
    SymFromInlineContextW,
    SymFromName,
    SymFromNameW,
    SymFromToken,
    SymFromTokenW,
    SymFunctionTableAccess,
    SymFunctionTableAccess64,
    SymFunctionTableAccess64AccessRoutines,
    SymGetDiaSession,
    SymGetExtendedOption,
    SymGetFileLineOffsets64,
    SymGetHomeDirectory,
    SymGetHomeDirectoryW,
    SymGetLineFromAddr,
    SymGetLineFromAddr64,
    SymGetLineFromAddrEx,
    SymGetLineFromAddrW64,
    SymGetLineFromInlineContext,
    SymGetLineFromInlineContextW,
    SymGetLineFromName,
    SymGetLineFromName64,
    SymGetLineFromNameEx,
    SymGetLineFromNameW64,
    SymGetLineNext,
    SymGetLineNext64,
    SymGetLineNextEx,
    SymGetLineNextW64,
    SymGetLinePrev,
    SymGetLinePrev64,
    SymGetLinePrevEx,
    SymGetLinePrevW64,
    SymGetModuleBase,
    SymGetModuleBase64,
    SymGetModuleInfo,
    SymGetModuleInfo64,
    SymGetModuleInfoW,
    SymGetModuleInfoW64,
    SymGetOmapBlockBase,
    SymGetOmaps,
    SymGetOptions,
    SymGetScope,
    SymGetScopeW,
    SymGetSearchPath,
    SymGetSearchPathW,
    SymGetSourceFile,
    SymGetSourceFileChecksum,
    SymGetSourceFileChecksumW,
    SymGetSourceFileFromToken,
    SymGetSourceFileFromTokenW,
    SymGetSourceFileToken,
    SymGetSourceFileTokenW,
    SymGetSourceFileW,
    SymGetSourceVarFromToken,
    SymGetSourceVarFromTokenW,
    SymGetSymbolFile,
    SymGetSymbolFileW,
    SymGetSymFromAddr,
    SymGetSymFromAddr64,
    SymGetSymFromName,
    SymGetSymFromName64,
    SymGetSymNext,
    SymGetSymNext64,
    SymGetSymPrev,
    SymGetSymPrev64,
    SymGetTypeFromName,
    SymGetTypeFromNameW,
    SymGetTypeInfo,
    SymGetTypeInfoEx,
    SymGetUnwindInfo,
    SymInitialize,
    SymInitializeW,
    SymLoadModule,
    SymLoadModule64,
    SymLoadModuleEx,
    SymLoadModuleExW,
    SymMatchFileName,
    SymMatchFileNameW,
    SymMatchString,
    SymMatchStringA,
    SymMatchStringW,
    SymNext,
    SymNextW,
    SymPrev,
    SymPrevW,
    SymQueryInlineTrace,
    SymRefreshModuleList,
    SymRegisterCallback,
    SymRegisterCallback64,
    SymRegisterCallbackW64,
    SymRegisterFunctionEntryCallback,
    SymRegisterFunctionEntryCallback64,
    SymSearch,
    SymSearchW,
    SymSetContext,
    SymSetDiaSession,
    SymSetExtendedOption,
    SymSetHomeDirectory,
    SymSetHomeDirectoryW,
    SymSetOptions,
    SymSetParentWindow,
    SymSetScopeFromAddr,
    SymSetScopeFromIndex,
    SymSetScopeFromInlineContext,
    SymSetSearchPath,
    SymSetSearchPathW,
    SymSrvDeltaName,
    SymSrvDeltaNameW,
    SymSrvGetFileIndexes,
    SymSrvGetFileIndexesW,
    SymSrvGetFileIndexInfo,
    SymSrvGetFileIndexInfoW,
    SymSrvGetFileIndexString,
    SymSrvGetFileIndexStringW,
    SymSrvGetSupplement,
    SymSrvGetSupplementW,
    SymSrvIsStore,
    SymSrvIsStoreW,
    SymSrvStoreFile,
    SymSrvStoreFileW,
    SymSrvStoreSupplement,
    SymSrvStoreSupplementW,
    SymUnDName,
    SymUnDName64,
    SymUnloadModule,
    SymUnloadModule64,
    UnDecorateSymbolName,
    UnDecorateSymbolNameW,
    WinDbgExtensionDllInit,
);
