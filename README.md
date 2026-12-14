# T-Manual

离线说明书辅助工具（面向 WPS 商业版 + 企业加密环境）。

## 当前阶段：双路线可行性验证 (POC)

- `poc/src/Program.cs`：零依赖 .NET Framework 4.8 验证工具（覆盖方案 A 独立伴侣 WPS COM 自动化 + 方案 B WPS 原生 JSAPI 侧边栏加载项注册与本地免管理员权限静态服务）。
- `poc/wps-addon/`：WPS 原生 JSAPI 侧边栏加载项最小演示。
- `poc/build.ps1`：一键编译并打包成免安装绿色压缩包 `poc/TManual-POC-win10.zip`。
