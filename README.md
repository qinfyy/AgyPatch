# AgyPatch

Antigravity 登录补丁，解决 agy free-tier 登录出现 `Sorry, this account is ineligible to use Antigravity`

## 编译

需要 nightly Rust（扫描器使用 `std::simd`），由 `rust-toolchain.toml` 指定。

```powershell
cargo build --release
```

## 加载方式

把 `dbghelp.dll` 放到 `language_server.exe` 同目录即可，无需注入器。
