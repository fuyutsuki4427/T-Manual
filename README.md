# T-Manual · 说明书离线模板库

面向 **Windows 10 21H2+ 纯内网 + WPS 商业版 + 企业透明加密环境** 的离线说明书采集、复用、变量替换、预组交接与整本组装桌面工具。

## 核心能力

### 1. 连续采集模式（悬浮小工具 + 批量整理台）
- **置顶不抢焦点迷你悬浮窗**：点击顶部 **「连续采集」→「开启悬浮采集」** 后，在屏幕右侧弹出置顶迷你悬浮条；在 WPS / Word 中只需一路 `选中 → Ctrl+C`，系统自动防抖采集并实时显示首行建议标题与计数，支持随时「暂停 / 撤销上条」。
- **智能过滤与重复检测**：完整保留原始 RTF 字节与 HTML 视觉预览，支持同时采集纯图片（默认开启，可随时开关），自动过滤纯文本误复制并屏蔽本软件自身写入剪贴板的变化；按 SHA-256 哈希实时提示**队列内重复**与**模板库已有重复片段**；默认超过 15 分钟未采集自动暂停以保护剪贴板隐私。
- **防丢暂存与批量整理台**：所有采集条目自动持久化至 `data/capture_staging.db`，软件意外关闭不丢草稿。点击「完成整理」拉起主界面批量整理台：
  - 按标题编号（如 `第1章`、`1.`、`1.1`、`1.1.1`、`（一）`）自动推测章节层级，支持 `Tab` / `Shift+Tab` 快捷缩进微调与拖拽排序；
  - 支持在线改名、批量打标签、设为常规/并行章节、查看富文本/图片预览；
  - 纯图片支持直接挂接为相邻新建章节或已有章节的**并行备选图片**，或单独建章/跳过；
  - 选定目标父节点后一键事务化批量入库（同时兼容主模板库与预组工作区）。

### 2. 复制目录自动生成章节树
- **多来源目录智能清洗**：在左侧章节目录栏（主库与预组工作区均支持）点击 **「导入目录」**，支持直接 `Ctrl+V` 或点击「读取剪贴板」导入来自 WPS / Word 制表符目录、PDF 复制目录、Markdown 列表或 ASCII 树形结构的文本。
- **精准去噪与正文数字保护**：自动清理点线/省略号/制表符引导线与尾部页码（阿拉伯数字、罗马数字、复合页码、`第X页`、`P.X` 等）、折行独立页码、目录标题行及跨页重复页眉/页脚，同时保护正文中的合法数字与规格（如 `TE504`、`8F+8R`、`每 50 小时`、`Stage V`、`国 IV`、`12~24`）。
- **混合编号识别与交互微调**：支持 `八、` + `8.1` + `8.1.1`、`第一章` + `第一节`、`一、` + `（一）` + `1.` + `(1)` + `①`、`附录 A` + `A.1` 及缩进层级自动归一化；默认**保留章节编号**（可实时切换去编号），支持 `Tab` / `Shift+Tab` 调层级、`Alt+↑↓` 排序、单行改名、设并行章节、误过滤行一键恢复、统一打标签与单事务原子批量建树。

### 3. 多语言平行素材库（预置 6 语种 + 自定义扩展）
- **正交语种层架构**：同一章节节点按语种独立存储各自的 RTF 排版与变量绑定，**左侧目录树结构保持简洁不膨胀**，并天然共用章节元信息、并行备选图片库与数值类机型参数。
- **预置 6 语种 + 自定义扩展**：默认内置 **中文（`zh`）、英文（`en`）、法文（`fr`）、俄文（`ru`）、西班牙文（`es`）、葡萄牙文（`pt`）**，支持在顶部导航栏「语种管理」弹窗中按出口市场自由新增、改名或删除空语种（已有内容受保护防误删）。
- **章节内语种标签与原稿对照**：编辑区顶部直接切换章节内各语种标签（`✓` 已录入 / `+` 待补齐），空槽支持一键「复制中文模板」；编辑外文时可展开 **「对照中文原稿」** 面板，同屏查看中文正文、排版预览与已标变量列表；目录树支持显示各章语种覆盖徽标并一键筛选「缺当前语种」。
- **多语种组装与交接**：说明书组装支持按目标语种一键合并导出 Word，并可选勾选「缺目标语种时自动回退中文原稿」；连续采集支持选择入库语种；预组交接包（`.tmpre`）自动携带多语种内容与语种清单，兼容老数据库与老备份包无损迁移。

### 4. 章节目录、自定义标签、并行分支与备选图库
- **无限层级嵌套章节树**：每个节点既可作为分组容器，也可直接挂载 RTF 说明书片段；支持**长按拖拽排序与跨级移入**、节点复制（含子树）与全文搜索。
- **常规子章节与并行子章节（`normal` / `parallel`）**：
  - 支持在任意父章节下创建常规子章节或并行子章节（收录同模块多套可选配置版本），侧栏紫色标识清晰区分并支持筛选。
- **并行备选图片库 & 正文图片画廊**：
  - 自动提取 RTF 正文内嵌图片与 EMF 矢量图并支持离线画廊预览；每个章节可额外维护多张「并行备选图片」（支持剪贴板粘贴、文件导入与备注），一键复制回 WPS。
- **自定义章节标签**：支持大章节与子章节多标签配色展示、带层级继承的组合筛选以及全局标签重命名/移除。

### 5. 字节保真 RTF 模板库、表格感知编辑与精准变量替换
- **原生 RTF `&[u8]` 字节保真引擎**：从 WPS `Ctrl+C` 一键原格式入库，完整保留浮动表格、合并单元格、边框字体及组合图片（底图 + 引线 + 旋转/可编辑数字标注文本框 `\shptxt`）。
- **表格感知标变量视图**：结构化解析正文段落、合并单元格表格与组合图标注框，支持划词即绑、修改绑定规则、单章全局解耦与单处精准锚点防误伤定位。
- **单次扫描非级联替换与冲突保护**：杜绝 `A100→A200` / `A200→A300` 级联误伤与跨段误匹配；重叠绑定自动阻止导出/复制；支持变量说明备注。
- **同平台多机型方案（Presets）**：支持新建、克隆、切换整套机型参数与临时微调覆盖回写。

### 6. 说明书组装工作台 & 预组交接工作区（`.tmpre`）
- **全屏三栏组装工作台**：自由勾选章节、并行分支默认单选互斥（支持按组切换多选）、支持「单章边看边选」与「整份组装流预览」、全书变量汇总与导出前冲突体检。
- **预组与交接（`.tmpre` 便携项目包）**：
  - 发起人在「预组项目」勾选章节并添加全局、单章或章间缺口备注，导出 `.tmpre` 交接包；
  - 编写人导入 `.tmpre` 后在独立本机工作区（`data/preassemblies/`）自动保存修改，处理缺口备注、增补章节、调整变量，完成后可导出 Word 或另存新版 `.tmpre` 回传。

### 7. 多模式输出与离线便携存储
- **单章/整书 Word 导出 & 快捷打开**：后台静默调用本机 WPS / Word COM 导出 `.docx` / `.doc`（及零依赖 `.rtf`），支持「在 Word 中快捷打开审阅」与临时文件自动清理，以及「按序复制队列」。
- **便携 SQLite 存储与去重压缩**：主库存放于 `<exe_dir>/data/tmanual.db`（`DELETE` + `FULL` 适配企业透明加密），RTF 与图片按 SHA-256 去重压缩存储，支持在线整理压缩与带完整性校验、`.bak` 保护的 `.zip` 离线备份还原。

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
│   ├── App.vue                        # 主工作台、顶部工具栏与视图切换
│   ├── components/
│   │   ├── CaptureFloatingWidget.vue  # 连续采集置顶迷你悬浮窗
│   │   ├── ContinuousCaptureWorkbench.vue # 连续采集批量整理台
│   │   ├── CaptureItemInspector.vue   # 采集项预览与属性编辑面板
│   │   ├── TocImportModal.vue         # 复制目录自动生成章节树双栏弹窗
│   │   ├── LanguageManagerModal.vue   # 多语言预设与自定义语种管理弹窗
│   │   ├── ChapterTree.vue / TreeNodeItem.vue
│   │   ├── FragmentWorkspace.vue / FragmentImageGallery.vue / ParallelImageGallery.vue
│   │   ├── VariablePanel.vue / ManualAssemblyView.vue / AssemblyTreeBranch.vue
│   │   ├── CopyQueueDrawer.vue / PresetManagerModal.vue / BackupModal.vue / ConfirmModal.vue
│   │   └── preassembly/               # 预组项目库、发送面板、任务树与备注卡片
│   ├── composables/                   # useWorkspaceApi / usePreassemblyEditor
│   ├── services/tauri.ts              # Tauri IPC、连续采集事件监听与文件对话框封装
│   └── types/api.ts                   # 前后端共享 TypeScript 契约类型
└── src-tauri/                         # Tauri 2 Rust 后端
    ├── capabilities/default.json      # 主窗口与悬浮采集窗权限声明
    └── src/
        ├── lib.rs                     # 应用入口与全部 Tauri Command 注册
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

> 本项目所有 Rust 依赖已锁定在 `src-tauri/Cargo.lock`，支持在纯内网环境离线编译与测试。

```bash
# 安装前端依赖
pnpm install

# 前端类型检查与生产构建
pnpm build

# 启动开发模式
pnpm tauri dev

# 运行全部 Rust 离线单元测试（含连续采集、预组与本机 WPS/Word COM 导出测试）
cargo test --offline --manifest-path src-tauri/Cargo.toml

# 仅构建离线绿色可执行文件（输出至 src-tauri/target/release/t-manual.exe）
CARGO_NET_OFFLINE=true pnpm build:portable

# 一键离线构建、刷新本机标准便携目录 release/portable/（保留 data/）并生成纯净分发 ZIP
pnpm release:portable
```

> **清理旧发布杂项**：如需同步清理 `release/` 下历史临时包，可执行：
> ```powershell
> pwsh -NoProfile -File scripts/refresh-portable.ps1 -CleanLegacy
> ```
