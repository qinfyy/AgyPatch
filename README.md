# AgyPatch

Antigravity 登录补丁，解决 agy free-tier 登录出现 `Sorry, this account is ineligible to use Antigravity`

Gateway 模式保留配置中的完整 `modelId`，避免将 `gemini-4-hydrogen-high` 等模型名改成上游不支持的基础名称。补丁只修改进程内存，保留思考等级参数和模型能力，不修改 EXE 文件；目前已在 2.36.0 验证。

## 编译

需要 nightly Rust（扫描器使用 `std::simd`），由 `rust-toolchain.toml` 指定。

```powershell
cargo build --release
```

## 加载方式

把 `dbghelp.dll` 放到 `language_server.exe` 同目录即可，无需注入器。
