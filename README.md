# T-Manual · 说明书离线模板库

面向 **Windows 10 21H2+ 纯内网 + WPS 商业版 + 企业透明加密环境** 的离线说明书采集、复用、变量替换、预组交接与整本组装桌面工具。

运行环境需预装 WebView2。正式升级前，退出程序，按「备份 / 恢复」面板显示的实际路径复制整个 `data` 目录。先在隔离副本上验证迁移、交接和 WPS 输出。主库 ZIP 只含 `tmanual.db`，完整备份还要包括采集暂存、预组草稿和各工作区。详见 [便携使用说明](docs/PORTABLE_GUIDE.txt)、[重构报告](docs/重构报告.md) 和 [维护建议](docs/后续维护与发展建议.md)。

## 核心能力

### 1. 连续采集模式（悬浮小工具 + 批量整理台）
- **置顶不抢焦点迷你悬浮窗**：点击顶部 **「连续采集」→「开启悬浮采集」** 后，在屏幕右侧弹出置顶迷你悬浮条；在 WPS / Word 中只需一路 `选中 → Ctrl+C`，系统自动防抖采集并实时显示首行建议标题与计数，支持随时「暂停 / 撤销上条」。
- **智能过滤与重复检测**：完整保留原始 RTF 字节与 HTML 视觉预览，支持同时采集纯图片（默认开启，可随时开关），自动过滤纯文本误复制并屏蔽本软件自身写入剪贴板的变化；按 SHA-256 哈希实时提示**队列内重复**与**模板库已有重复片段**；默认超过 15 分钟未采集自动暂停以保护剪贴板隐私。
- **防丢暂存与批量整理台**：已写入 `data/capture_staging.db` 的条目可在下次启动时继续整理。点击「完成整理」拉起主界面批量整理台：
  - 按标题编号（如 `第1章`、`1.`、`1.1`、`1.1.1`、`（一）`）自动推测章节层级，支持 `Tab` / `Shift+Tab` 快捷缩进微调与拖拽排序；
  - 支持在线改名、批量打标签、设为常规/并行章节、查看富文本/图片预览；
  - 纯图片支持直接挂接为相邻新建章节或已有章节的**并行备选图片**，或单独建章/跳过；
  - 支持 **「新建章节」** 与 **「写入已有章节（多语种）」** 两种入库模式：切到非默认语种（如英文、法文、俄文等）且目录树已有章节时自动切换为「写入已有章节」，支持单条直接写入目标章节、多条逐行指定或一键 **「编号智能匹配 / 顺位绑定」** 批量填入对应已有章节的多语种槽位（不会新建多余子章节，并拦截重复目标防误覆盖），事务化原子入库（同时兼容主模板库与预组工作区）。同一编号有多个候选时由用户指定。显式挂图与已有章节绑定跟随工作区，覆盖已有语种原稿前会列出范围并复核。

### 2. 复制目录自动生成章节树
- **多来源目录智能清洗**：在左侧章节目录栏（主库与预组工作区均支持）点击 **「导入目录」**，支持直接 `Ctrl+V` 或点击「读取剪贴板」导入来自 WPS / Word 制表符目录、PDF 复制目录、Markdown 列表或 ASCII 树形结构的文本，完整覆盖「章（`一、` / `十五、`）→ 节（`15.1`）→ 小节（`15.1.1`）→ 四级标题（`15.1.1.1`）」等四级及以上规范编号。
- **精准去噪与正文数字保护**：自动清理点线/省略号/制表符引导线与尾部页码（阿拉伯数字、罗马数字、复合页码、`第X页`、`P.X` 等）、折行独立页码、目录标题行及跨页重复页眉/页脚，同时保护正文中的合法数字与规格（如 `TE504`、`8F+8R`、`每 50 小时`、`Stage V`、`国 IV`、`12~24`）。
- **混合编号识别与交互微调**：支持 `八、` + `8.1` + `8.1.1`、`第一章` + `第一节`、`一、` + `（一）` + `1.` + `(1)` + `①`、`附录 A` + `A.1` 及缩进层级自动归一化；默认**保留章节编号**（可实时切换去编号），支持 `Tab` / `Shift+Tab` 调层级、`Alt+↑↓` 排序、单行改名、设并行章节、误过滤行一键恢复、统一打标签与单事务原子批量建树。

### 3. 多语言平行素材库（预置 6 语种 + 自定义扩展）
- **正交语种层架构**：同一章节节点按语种独立存储各自的 RTF 排版与变量绑定，**左侧目录树结构保持简洁不膨胀**，并天然共用章节元信息、并行备选图片库与数值类机型参数。
- **预置 6 语种 + 自定义扩展**：默认内置 **中文（`zh`）、英文（`en`）、法文（`fr`）、俄文（`ru`）、西班牙文（`es`）、葡萄牙文（`pt`）**，支持在顶部导航栏「语种管理」弹窗中按出口市场自由新增、改名或删除空语种（已有内容受保护防误删）。
- **章节内语种标签与原稿对照**：编辑区顶部直接切换章节内各语种标签（`✓` 已录入 / `+` 待补齐），空槽支持一键「复制中文模板」；编辑外文时可展开 **「对照中文原稿」** 面板，同屏查看中文正文、排版预览与已标变量列表；目录树支持显示各章语种覆盖徽标并一键筛选「缺当前语种」。
- **多语种组装与交接**：说明书组装支持按目标语种一键合并导出 Word，并可选勾选「缺目标语种时自动回退中文原稿」；连续采集支持选择入库语种，并可直接以「写入已有章节（多语种）」模式将外文采集内容逐条或按编号/顺位批量填入已搭建好的中文章节多语种槽位；预组交接包（`.tmpre`）自动携带多语种内容与语种清单，旧单语库和缺少语种字段的旧交接包按中文迁移。

### 4. 章节目录、自定义标签、并行分支与备选图库
- **多层章节树**：每个节点既可作为分组容器，也可直接挂载 RTF 说明书片段；支持**长按拖拽排序与跨级移入**、节点复制（含子树）与全文搜索。
- **常规子章节与并行子章节（`normal` / `parallel`）**：
  - 支持在任意父章节下创建常规子章节或并行子章节（收录同模块多套可选配置版本），侧栏紫色标识清晰区分并支持筛选。
- **并行备选图片库 & 正文图片画廊**：
  - 自动提取 RTF 正文内嵌图片与 EMF 矢量图并支持离线画廊预览；每个章节可额外维护多张「并行备选图片」（支持剪贴板粘贴、文件导入与备注），一键复制回 WPS。
- **自定义章节标签**：支持大章节与子章节多标签配色展示、带层级继承的组合筛选以及全局标签重命名/移除。

### 5. 字节保真 RTF 模板库、表格感知编辑与精准变量替换
- **原生 RTF `&[u8]` 字节保真引擎**：从 WPS `Ctrl+C` 一键原格式入库，完整保留浮动表格、合并单元格、边框字体及组合图片（底图 + 引线 + 旋转/可编辑数字标注文本框 `\shptxt`）。
- **表格感知标变量视图**：结构化解析正文段落、合并单元格表格与组合图标注框，支持划词即绑、修改绑定规则、单章全局解耦与单处精准锚点防误伤定位。
- **单次扫描非级联替换与冲突保护**：杜绝 `A100→A200` / `A200→A300` 级联误伤与跨段误匹配；重叠绑定自动阻止导出/复制；支持变量说明备注。
- **机型方案（Presets）**：同一库内共享变量和方案。临时值优先于机型方案，机型值优先于变量基础值。按修改项保存，删除当前方案会回到基础值。无表头的数字默认单处绑定，已有变量由编写人指定。空值或含 NUL 的参数须先处理或明确选择保留原文。重叠冲突始终阻止成品输出。

### 6. 说明书组装工作台 & 预组交接工作区（`.tmpre`）
- **全屏三栏组装工作台**：自由勾选章节、并行分支默认单选互斥（支持按组切换多选）、支持「单章边看边选」与「整份组装流预览」、全书变量汇总与导出前冲突体检。
- 按标签快选遵循平台筛选，遇到同组多个候选时保留手选。缺译章节可补录、明确跳过或启用中文回退。按序复制队列记住每项的实际语种，复制时读取当前机型和临时参数。
- **Word 页面格式预设 & 章节单独分栏（1 栏 / 2 栏）**：
  - 默认按说明书规范套用 **A4 纵向、上下左右页边距 2 cm、装订线 0 cm 靠左、等宽两栏（栏距 0.75 cm、无分隔线）、连续分节符**，同时在组装导出区提供可折叠的「Word 页面格式预设」面板按需调整（纸张规格 A4/A5/B5/Letter、方向、四边距、装订线、栏距、分隔线与连续/下一页分节符，并支持一键恢复规范默认）。
  - 任意章节可在新建/编辑弹窗、编辑工作台顶部、图文视觉预览栏或组装单章预览栏一键切换 **单栏 / 两栏**（同步持久化并在 `.tmpre` 预组包中无损传递）；单章与整本预览均按模拟纸张比例实时渲染两栏流式近似效果与分节提示。
- **预组与交接（`.tmpre` 便携项目包）**：
  - 发起人在「预组项目」勾选章节并添加全局、单章或章间缺口备注，导出 `.tmpre` 交接包；
  - 编写人导入 `.tmpre` 后在独立本机工作区（`data/preassemblies/`）自动保存修改，处理缺口备注、增补章节、调整变量，完成后可导出 Word 或另存新版 `.tmpre` 回传。

### 7. 多模式输出与离线便携存储
- **单章/整书 Word 导出 & 快捷打开**：后台静默调用本机 WPS / Word COM 导出 `.docx` / `.doc`，单章另支持直接保存 `.rtf`。使用 COM 时，自动对每个 Word 节写入页面设置与分栏数，并在单栏↔两栏章节切换处自动插入连续/下一页分节符；支持「在 Word 中快捷打开审阅」与临时文件自动清理，以及「按序复制队列」。
- **便携 SQLite 存储与去重压缩**：主库优先位于 `<exe_dir>/data/tmanual.db`。沿用 `DELETE` 日志与 `FULL` 同步，RTF 按内容去重。备份前校验快照中的原稿和并行图片。导入时先在临时库升级，保留当前库的 `.bak` 快照，再通过 SQLite 事务写回。重复恢复依次生成 `.1.bak`、`.2.bak` 等。恢复后重新选择采集目标和组装清单。

## 项目结构与标准化发布目录

```text
e:\Manual
├── docs/
│   └── PORTABLE_GUIDE.txt             # 便携版《使用说明.txt》受控源文档
├── scripts/
│   └── refresh-portable.ps1           # 离线构建 + 刷新便携目录 + 打包纯净 ZIP 脚本
├── release/                           # 统一便携发布目录（已纳入 .gitignore）
│   ├── portable/                      # 本机标准绿色便携运行目录（刷新时自动保留 data/）
│   │   ├── T-Manual.exe               # 最新便携可执行程序
│   │   ├── 使用说明.txt                # 自动同步自 docs/PORTABLE_GUIDE.txt
│   │   └── data/                      # 运行时数据目录（tmanual.db / capture_staging.db / preassemblies/）
│   └── T-Manual-v0.1.0-win10-portable.zip  # 纯净分发压缩包（自动排除 data/）
├── src/                               # Vue 3 + TypeScript + Tailwind CSS v4 前端
│   ├── main.ts                        # 入口路由（主窗口 WorkspaceHost / ?mode=capture 迷你悬浮窗）
│   ├── WorkspaceHost.vue              # 主模板库与预组工作区宿主切换
│   ├── App.vue                        # 主工作台编排与全局状态协调
│   ├── components/
│   │   ├── AppHeaderBar.vue / PaneSplitter.vue / ToastStack.vue # 顶栏、共享三栏拖拽分割条与消息堆叠
│   │   ├── CaptureFloatingWidget.vue  # 连续采集置顶迷你悬浮窗
│   │   ├── ContinuousCaptureWorkbench.vue # 连续采集批量整理台
│   │   ├── CaptureItemInspector.vue   # 采集项预览与属性编辑面板
│   │   ├── TocImportModal.vue         # 复制目录自动生成章节树双栏弹窗
│   │   ├── LanguageManagerModal.vue   # 多语言预设与自定义语种管理弹窗
│   │   ├── ChapterTree.vue / TreeNodeItem.vue / tree/ # 章节树与新建编辑、单章/全局标签弹窗
│   │   ├── FragmentWorkspace.vue / FragmentImageGallery.vue / ParallelImageGallery.vue / workspace/ # 表格感知编辑、多语种原稿对照、对照图条、视觉预览与绑定弹窗
│   │   ├── ManualAssemblyView.vue / AssemblyTreeBranch.vue / WordPageLayoutCard.vue / assembly/ # 组装选章、单章/整本预览、变量汇总导出与语种回退子组件
│   │   ├── VariablePanel.vue / CopyQueueDrawer.vue / PresetManagerModal.vue / BackupModal.vue / ConfirmModal.vue
│   │   └── preassembly/               # 预组项目库、发送面板、任务树与备注卡片
│   ├── composables/                   # 工作区 API、当前片段、复制队列、预览缓存、预组保存与布局
│   ├── utils/                         # 章节排序、采集匹配、绑定建议、表格、页面与预览
│   ├── services/tauri.ts              # Tauri IPC、连续采集事件监听与文件对话框封装
│   └── types/api.ts                   # 前后端共享 TypeScript 契约类型
└── src-tauri/                         # Tauri 2 Rust 后端
    ├── capabilities/default.json      # 主窗口与悬浮采集窗权限声明
    └── src/
        ├── lib.rs                     # 应用入口与全部 Tauri Command 注册
        ├── files.rs                   # 同卷暂存、关闭刷盘后发布成品
        ├── commands/                  # 主库、预组与连续采集 IPC 命令层
        ├── continuous_capture/        # 连续采集监听、防抖、标题/层级启发式、暂存库与事务入库
        ├── toc_import.rs              # 多样化目录文本清洗与混合编号层级解析引擎
        ├── clipboard/                 # Win32 原生剪贴板读写与自写屏蔽
        ├── db/                        # SQLite 架构、多语种与历史迁移、去重压缩存储、并行图片、备份与单测
        ├── preassembly/               # .tmpre 预组包打包/导入与工作区管理
        ├── rtf/                       # 字节保真 RTF 解析、表格布局、图片/EMF 提取与替换引擎
        ├── html_preview/              # 离线 CF_HTML 提取、补图与安全清洗
        └── word_export/               # Windows COM 单章/多章 Word 合并导出与快捷打开
```

## 本地开发与离线构建

本次验证使用 Windows、Node 24.14.1、pnpm 10.33.0 和 Rust 1.100.1。开发机需预备 MSVC 工具链、Windows SDK、pnpm store、Cargo registry 和锁文件对应的依赖。前端测试由 Node 直接加载 TypeScript。离线构建使用已准备的缓存。新开发机可先在允许联网的开发环境执行 `pnpm install --frozen-lockfile` 与 `cargo fetch --locked --manifest-path src-tauri/Cargo.toml`。

```powershell
$env:CARGO_NET_OFFLINE = 'true'
$env:npm_config_offline = 'true'
pnpm install --offline --frozen-lockfile
pnpm test
pnpm build
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --offline --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check

# 独立合成性能夹具，五次取中位数
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib library_scale -- --ignored --nocapture --test-threads=1

# 开发调试请使用隔离数据目录
pnpm tauri dev

# 本地构建输出到 src-tauri/target/release/t-manual.exe
pnpm build:portable

# 正式刷新 release/portable/ 与制作分发 ZIP 时单独执行
pnpm release:portable
```

> **清理旧发布杂项**：如需同步清理 `release/` 下历史临时包，可执行：
> ```powershell
> pwsh -NoProfile -File scripts/refresh-portable.ps1 -CleanLegacy
> ```
