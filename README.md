# AgyPatch

Antigravity 登录补丁，解决 agy free-tier 登录出现 `Sorry, this account is ineligible to use Antigravity`

Gateway 模式保留配置中的完整 `modelId`，避免将 `gemini-4-hydrogen-high` 等模型名改成 `gemini-4-hydrogen`

## 编译

需要 nightly Rust（扫描器使用 `std::simd`），由 `rust-toolchain.toml` 指定

```powershell
cargo build --release
```

## 加载方式

把 `dbghelp.dll` 放到 `language_server.exe` 同目录即可，无需注入器

## 配置

首次加载时会在 `dbghelp.dll` 所在目录自动创建 `AgyPatch.xml`，配置缺省值如下，修改后重启进程生效：

```xml
<?xml version="1.0" encoding="utf-8"?>
<AgyPatch>
    <Login>true</Login>
    <Gateway>false</Gateway>
</AgyPatch>
```
