# Muxi

Muxi 是一个使用 Rust 编写的、以任务为中心的 Vim 模态终端编码助手。

项目当前处于 **0.1 前期开发阶段**。现有可运行版本提供：

- Ratatui/Crossterm 终端界面
- Anthropic Messages API 单轮文本流式请求
- Provider、模型和 Token 用量状态展示
- 类 Emacs 的 `Ctrl+X f` 文件打开快捷键
- `Alt+O`（macOS `Cmd+O`）Workspace Sidebar：多 workspace 列表、切换与持久化，添加时通过系统原生目录选择框选择文件夹，文件操作限定在当前 workspace 边界内
- 带 Vim `relativenumber` 的单文件 UTF-8 文本编辑 Buffer
- 基础任务状态机、SQLite 事件日志、内容寻址存储与安全文件读取原语

> 任务执行、工具调用、Git/Shell 操作、计划审批、验证、评审和会话恢复等能力仍在开发中，尚未全部接入主程序。

## 目录

- [桌面应用](#桌面应用)
- [系统要求](#系统要求)
- [快速开始](#快速开始)
- [配置大模型](#配置大模型)
- [界面与状态栏](#界面与状态栏)
- [快捷键总览](#快捷键总览)
- [文件 Buffer](#文件-buffer)
- [Rewind 回滚](#rewind-回滚)
- [命令模式](#命令模式)
- [Workspace 结构](#workspace-结构)
- [开发与验证](#开发与验证)
- [当前限制](#当前限制)
- [路线图](#路线图)
- [许可证](#许可证)

## 桌面应用

项目同时提供独立的 Tauri 桌面应用，不需要在终端中操作界面；原有终端版本仍可使用。桌面版包含工作区切换（每个工作区可包含多个项目）、文件搜索与编辑、语法高亮、多轮对话、项目记忆和会话内回溯。

桌面版运行需要 WebView2 Runtime（安装包会在系统缺少时自动联网安装）。构建并启动桌面版：

```sh
cargo run --manifest-path desktop/src-tauri/Cargo.toml
```

### Windows 安装包

生成双击即装的 NSIS 安装包（按当前用户安装，不需要管理员权限）。先构建 release 版本，再用已安装的 NSIS 3.x 编译安装脚本：

```sh
cargo build --release --manifest-path desktop/src-tauri/Cargo.toml
cd desktop/src-tauri/installer
makensis -INPUTCHARSET UTF8 installer.nsi
```

安装包输出到 `release/Muxi-Setup-0.1.0.exe`。安装程序会创建开始菜单和桌面快捷方式；系统缺少 WebView2 时会自动联网安装；卸载不会删除 `~/.muxi` 中的配置、项目或会话数据。

如果本机可以访问 GitHub，也可以使用 Tauri 官方打包（输出到 `desktop/src-tauri/target/release/bundle/nsis/Muxi_0.1.0_x64-setup.exe`）：

```sh
npx --yes @tauri-apps/cli build --bundles nsis
```

安装包未做代码签名，从网络分发时 Windows SmartScreen 可能提示“未知发布者”，选择“更多信息 → 仍要运行”即可。

使用 `Ctrl+P` 打开文件搜索，`Ctrl+J` / `Ctrl+K` 或方向键选择，`Enter` 打开；`Ctrl+S` 保存文件。保存前会检查磁盘内容是否在读取后发生变化。编辑器提供带语法高亮的自动补全：输入至少 2 个字符后弹出候选（当前文件词元与语言关键字），`↑` / `↓` 或 `Ctrl+J` / `Ctrl+K` 选择，`Tab` / `Enter` 接受，`Esc` 关闭，`Shift+Enter` 换行。

编辑器默认启用 Vim 模式：打开文件后为 `NORMAL`，块状光标显示当前位置，左侧行号栏使用 `relativenumber`（当前行显示 `0`，其余显示与当前行的距离），底部状态栏显示当前模式。常用按键：

| 模式 / 按键 | 功能 |
|---|---|
| `h` `j` `k` `l`、方向键 | 左右移动 / 上下移动 |
| `w` `b` `e`、`0` `^` `$`、`gg` `G`、`f` `F` `t` `T` + 字符 | 按词、按行、按字符移动（支持数字前缀） |
| `i` `a` `I` `A` `o` `O` | 进入 `INSERT` 模式 |
| `x` `X` `r` `s`、`dd` `D` `C` `Y` `S`、`cc` `yy`、`p` `P` | 删除、替换、复制粘贴（`d`/`y`/`c` 可配合移动命令） |
| `u`、`Ctrl+Z` / `Ctrl+R`、`Ctrl+Shift+Z` | 撤销 / 重做（编辑器内置撤销历史） |
| `v` `V`，再按 `d` `y` `c` | 字符 / 行可视模式 |
| `:` | 打开命令行：`:w`、`:q`、`:q!`、`:wq`、`:x` |
| `Esc` | 返回 `NORMAL` |

自动补全只在 `INSERT` 模式弹出；`NORMAL` / `VISUAL` 模式下普通字符不会写入文件。

编辑器右上角提供「Format code / 格式化代码」按钮：支持 Rust、JavaScript/TypeScript、JSON、CSS、Go 和 Java/C 系文件，按语言使用固定缩进（Go 为 Tab，JS/JSON/CSS 为 2 空格，Rust/Java 等为 4 空格），只调整行首缩进并去掉行尾空白，字符串、正则字面量、注释和跨行字符串的原始排版保持不变。格式化作为一步操作进入编辑器撤销历史，可用 `u` / `Ctrl+Z` 撤销、`Ctrl+R` / `Ctrl+Shift+Z` 重做，不会自动保存；Markdown 等未支持的类型会提示暂不支持。

右上角的 ⚙ 按钮打开设置。设置改为左侧导航、右侧内容的布局，分为「通用 / General」「外观 / Appearance」「Agent」三节：左侧点击或在导航上按 `↑` / `↓` / `Home` / `End` 切换，右侧只显示当前一节，标题和说明随所选节变化，关闭后再次打开会停留在上次查看的一节。通用里可在 `English`（默认）和 `简体中文` 之间切换界面语言，切换会立即生效并保存在本机（`localStorage` 的 `muxi.language`），重启后继续使用所选语言。外观里可以选择自己的头像：内置 10 个默认头像（扁平、线稿、像素、几何低多边形、霓虹、双色调、剪纸、水彩、卡通、马赛克，风格与人物设定各不相同），点选后立刻显示在你的每条提问旁；也可以选回默认的「你」文字头像。选择保存在 `localStorage` 的 `muxi.avatar`，重启后保持，头像图片随应用内置于 `ui/avatars/`，不联网加载。

设置按钮左侧依次新增终端按钮和源代码管理按钮：终端按钮点击后会在应用底部打开内嵌终端面板，而不是另开系统窗口；再次点击或面板右上角的 `×` 会收起面板，已运行的 Shell 和标签会保留。面板支持多个终端标签、`＋` 新建标签、标签上的 `×` 结束对应 Shell，顶部边缘可拖拽调整高度（方向键微调、双击重置），高度保存在 `localStorage` 的 `muxi.terminalHeight`。Windows 上可在「设置 → 通用 → 默认 Shell」中选择 `Windows PowerShell`（默认）、`PowerShell 7`、`命令提示符` 或 `Ubuntu (WSL)`，选择保存在 `localStorage` 的 `muxi.terminal`，只影响新开的标签；macOS / Linux 使用登录 Shell。终端由后端 PTY（`portable-pty` + ConPTY）驱动、前端用 xterm.js 渲染，输出通过 Tauri 事件推送，输入、窗口尺寸变化和关闭都走后端命令；Shell 缺失或启动失败时显示提示，不影响应用本身。没有活动项目时按钮禁用。

Agent 这一节用于自定义助手本身：「名称」会替换 AI 助手标题栏的显示名（默认「AI 助手 / AI Assistant」），「自定义指令」会追加到每次请求的系统提示词末尾，用来固定回答语言、口吻或工作习惯（例如「始终用中文回答，优先给出 Rust 示例」）。两项都保存在本机（`localStorage` 的 `muxi.agentName` / `muxi.agentInstructions`），对这台电脑上的所有项目生效；指令最长 8000 字符，后端会再次裁剪和限长，空白内容视为未设置，压缩历史摘要时不会带上自定义指令。这一节还有「路由 / Routes」列表：第一项是「默认」，沿用 Muxi 当前配置；随后是自己添加的路由（标注「自定义」）；再往下是 CC Switch 中可用的 provider（只读，标注「CC Switch」）。列表上方的「添加路由」会展开表单，填写名称、请求地址、API Key、模型名和鉴权方式（`Bearer` 或 `x-api-key`）；请求地址可填基础地址或完整的 `/v1/messages` 地址，末尾的 `/v1`、`/v1/messages` 和斜杠会被自动去掉，再由后端拼接 `/v1/messages`。自定义路由可以编辑和删除，编辑时把 API Key 留空表示保留原密钥。列表的单选与输入框旁的模型选择共用同一个 `muxi.model`（自定义路由的值为 `route:<id>`），切换后输入框、侧栏模型名和后端请求立即同步；删除当前选中的路由会自动回退到默认路由。自定义路由保存在 `~/.muxi/muxi.db` 的 `agent_routes` 表，API Key 只留在后端，界面只收到脱敏字段和 `hasKey` 标记，列表、模型选项和错误信息里都不会出现密钥。

AI 输入框采用两段式布局：多行输入区域在上，底部工具栏左侧是添加附件（＋）、语音输入和展开输入框按钮，右侧是模型下拉、朗读按钮和圆形发送按钮；模式下拉位于对话面板标题栏。输入区会随内容自动增高，展开按钮可把编辑区扩大到约 160–360 px、再次点击收起，展开状态保存在 `localStorage` 的 `muxi.composerExpanded`。语音按钮调用 WebView 的语音识别（首次使用会请求麦克风权限），朗读按钮使用系统语音合成朗读最近一条 AI 回复；环境不支持时会给出提示。`Manual` / `Auto` / `Plan` 三种模式的下拉位于标题栏右侧（默认 `Manual`），也可在输入框内用 `Shift+Tab` 循环切换，选择保存在本机（`localStorage` 的 `muxi.mode`）。`Manual` 每一步都先说明并等待确认；`Auto` 直接执行并给出结果；`Plan` 只输出执行计划、不修改文件。模式会作为指令随每次请求发送给模型，未知值回退为 `Manual`。

输入框底部工具栏还有模型选择，模型列表由 CC Switch 的 provider（只读读取 `~/.cc-switch/cc-switch.db` 中 `app_type=claude` 的行）和在设置里添加的自定义路由组成。第一项「默认 · <模型>」沿用 Muxi 当前配置（工作区 `muxi.toml`、Claude Code 的 `settings.json` 或全局配置，通常是 CC Switch 的本地代理）；其余选项按 CC Switch 中配置的名称列出，某个 provider 的请求模型与名称不同时会同时显示，例如 `gpt-6.1 · gpt-6.1-sol`；自定义路由排在最后，显示其名称与模型。选择某个 provider 后，请求会直接使用该 provider 自己的网关地址、模型和凭据，不再经过默认配置；选择自定义路由时则使用该路由保存的地址、模型、鉴权方式和 API Key；上下文压缩也使用同一个模型。选择保存在 `localStorage` 的 `muxi.model`，重启后保持；如果对应 provider 或自定义路由已被删除，会自动回退到默认配置。只有 provider id、名称和模型名会传到界面，地址与密钥始终留在后端，不会通过 IPC 发送；自定义路由在设置里管理。CC Switch 未安装或没有可用 provider 时，模型选择会隐藏（自定义路由仍可在设置中管理）。切换模型不会清空对话。

AI 回复按 Markdown 渲染成排版后的内容：标题、段落、粗体 / 斜体 / 删除线、行内代码、围栏代码块（按语言高亮并带「复制」按钮）、有序 / 无序列表（含嵌套和任务列表）、引用、分割线与表格（含列对齐）都会正常显示；链接点击后复制地址，而不会在应用内跳转。渲染只发生在显示层：模型输出中的原始 HTML 会被当作普通文字显示，永远不会插入页面；`javascript:`、`data:` 等非 `http(s)` / `mailto` 地址不可点击。流式回复在接收过程中约每 32 毫秒重绘一次，尚未闭合的加粗标记或代码围栏先按原文显示，随后自动完成排版；超过 20 万字符的回复回退为纯文本。用户自己的提问始终按纯文本显示；保存的对话原文和发送给模型的历史不会被改写，回溯与上下文压缩不受影响。

AI 输入框支持附件：可以直接粘贴剪贴板里的截图（一次可多张），也可以点击输入框左下角的 ＋ 通过文件选择器一次添加多个文件。支持 PNG / JPEG / GIF / WebP 图片、PDF 和 UTF-8 文本文件；单条消息最多 8 个附件，图片单张不超过 5 MB、PDF 不超过 8 MB、文本不超过 256 KB、合计不超过 20 MB，不支持的类型会被拒绝并提示。附件以缩略图或文件标签显示在输入框上方，可逐个移除；不写文字、只发附件也可以。发送后附件随消息一起显示，并保存在该工作区的对话记录中，重启或切换项目后仍然可见；后续提问时模型也能继续看到历史附件。压缩较早对话时只把文本附件交给摘要，图片和 PDF 不会重复上传。图片与 PDF 以 base64 直接随请求发送给你配置的模型服务，不经过其它中转存储。

输入框支持类似 Claude 的 `@` 文件引用：在词首输入 `@` 会弹出当前项目的文件列表，继续输入会按文件名、路径前缀、子串或模糊子序列过滤（最多显示 50 条）。`↑` / `↓` 或 `Ctrl+K` / `Ctrl+J` 移动选择，`Enter` / `Tab` 插入，`Esc` 关闭且不修改文本，也可以直接点击某一行。`name@host` 这类词中间的 `@` 不会触发；光标在标记中间时选中文件会替换整个 `@path` 标记并保留后面的文字。选中后会在输入框插入 `@相对路径 `，同时通过 `read_attachment` 把该文件内容作为附件加入消息——桌面版没有工具调用循环，只有这样才能让模型真正读到文件。重复选择同一个文件不会重复添加附件，移除附件后可以重新选择；引用也计入 8 个附件上限。手动输入的 `@path` 只会作为普通文字发送，不会自动附加文件内容。文件列表跟随界面语言，并支持键盘和读屏访问。

每个工作区拥有共享的 AI 对话：提问与回复按工作区保存在本机 `~/.muxi/muxi.db`，在同一工作区内切换项目时对话保持不变，切换工作区或重启后会自动恢复对应工作区的历史。对话是多轮的，每次请求都会携带该工作区的历史消息；当上下文接近模型窗口（估算约 9 万 token）时，较早的消息会自动压缩成摘要后继续对话，最近约 1.2 万 token 的消息保持原文。界面上保留完整记录，并在压缩位置显示标记，可展开查看摘要。发送消息后、首段回复到达前，会话区会显示带三个跳动圆点和「正在思考…」的助手占位，发送按钮同时变为加载转圈；收到首段文本后占位自动移除，本轮结束或失败后发送按钮恢复。每条正常结束的 AI 回复下方会显示一行状态，例如 `✳ Worked for 1m 10s · done 10:28 AM`（中文界面为「✳ 工作 1分10秒 · 完成于 上午10:28」）：时长从提交问题到收到完成事件计算，时间取完成时刻；重启后从数据库消息的 `created_at` 还原（精确到秒），没有时间戳的旧消息不显示状态行。请求进行中，同一条回复（或「正在思考…」占位）下方会先显示实时状态 `✳ Boondoggling… (13m 19s · ↓ 27.1k tokens)`：动词每 5 秒轮换，时长每秒刷新，token 数取自 provider 的用量事件（输入包含缓存读取 / 写入的 token，加上累计输出 token）；provider 不上报用量时只显示时长。完成或失败后实时状态会被移除，正常结束时替换为完成状态行。项目记忆遵循 Claude Code 的规则：当前项目根目录及上级目录的 `CLAUDE.md`、根目录 `.claude/CLAUDE.md`、同一工作区内其他项目的 `CLAUDE.md` 和用户全局 `~/.claude/CLAUDE.md` 都会自动加入每次请求（单文件最多 12,000 字符，合计最多 24,000 字符）。在对话中右键自己的问题，可选择「回溯到此消息发送之前」：应用会恢复该提问之后被跟踪的文件修改，并把本地对话截断到该提问之前；同一菜单还提供「重新生成回答」，用于重新生成该提问之后的回复，该提问尚未得到完成回答时该项禁用。检查点按工作区持久化保存在 `~/.muxi/muxi.db`，重启应用或切换工作区后会自动恢复（每个工作区最多保留最近 50 个），切换 Git 分支或删除工作区时清空，在同一工作区内切换项目则不会丢失对话和检查点。对于持久化功能上线前已存在的历史提问，启动时会根据本地对话重建仅含对话的检查点，右键仍可回溯对话（当时未记录文件修改，无法恢复代码）。右键 AI 回复可复制原始 Markdown、把回复内容作为新提问填入输入框（不会自动发送），或选择「重新生成回答」：重新生成会复用产生该回复的提问，不新增用户消息，并删除该回复及其之后的所有轮次（后面还有消息时先弹出确认）；本地对话会在被替换的回复处截断，属于被删除轮次的回溯检查点同时清除，新回复直接替换原位置流式显示。请求进行中时「重新生成」不可用。右键菜单只在文件树条目和对话消息上可用，其他区域会禁用浏览器默认右键菜单。

桌面端启动时默认只显示 AI 助手，编辑器处于折叠状态，需要时点击 AI 面板标题栏的 `»` 展开；展开后再次启动会保持两个面板，布局偏好在 `localStorage` 的 `muxi.collapsedPanel` 中记录（`editor` / `chat` / `both`，`both` 表示两侧都显示）。编辑器与 AI 面板之间可以拖动分隔条调整宽度（向左拖动 AI 变宽、编辑器变窄，反向亦然）；聚焦分隔条后可用方向键微调、双击或回车恢复默认，宽度保存在 `localStorage` 的 `muxi.chatWidth`。两个面板标题栏右侧的 `«` / `»` 按钮可以折叠对应面板：折叠编辑器后 AI 助手占满内容区，折叠 AI 助手后编辑器占满；另一侧标题栏会出现恢复按钮。编辑器折叠时打开文件会自动恢复编辑器，并记住展开后的布局。两个面板下方新增横跨内容区的状态栏：左侧显示当前项目名称与路径，点击列出当前工作区的全部项目以便切换，并提供「添加项目」；右侧显示当前项目的 Git 分支，点击列出本地分支并切换。切换分支会清空当前打开的文件与回溯检查点，模型请求进行中会被拒绝；非 Git 仓库显示「不是 Git 仓库」并禁用分支菜单。左侧边栏新增文件树：按工作区文件列表构建，可展开/折叠目录，点击文件直接打开，右上角可刷新；通过搜索打开文件时会自动展开所在目录并高亮当前文件。文件树高度随窗口自适应，占满侧栏剩余空间，内容超出时在树内滚动，不会把整个界面撑高。在文件树中右键文件或文件夹会弹出菜单，可复制相对路径（以当前项目文件夹名开头，例如 `agent/src/main.rs`）、复制绝对路径，或在系统文件管理器中打开所在位置（Windows 上文件会在资源管理器中选中，文件夹直接打开；路径由后端校验必须位于当前工作区内）。左侧边栏本身也可以拖拽右缘调整宽度：范围 170–480 px，并会随窗口宽度收紧以保证主内容区可用；聚焦分隔条后方向键微调，双击或回车恢复 228 px 默认宽度，宽度保存在 `localStorage` 的 `muxi.sidebarWidth`，窗口窄于 550 px 时自动恢复紧凑图标栏。编辑器还支持两种只读预览：打开 PNG / JPEG / GIF / WebP / BMP / ICO / AVIF 图片时直接显示图片（超过 20 MB 拒绝预览），顶部显示像素尺寸与文件大小，可在「适应窗口」与 100% 之间切换并滚动查看大图；打开 `.db` / `.sqlite` / `.sqlite3` 时以只读方式浏览 SQLite 数据库，左侧列出表和视图（视图带「视图」标记），右侧显示列名与类型、总行数以及最多 200 行数据（单元格最多显示 400 个字符，BLOB 显示字节数，NULL 单独标出），点击左侧条目可切换表。预览模式下保存与格式化按钮禁用，`Ctrl+S` 不会写入文件；文件不是有效的 SQLite 数据库时会提示错误并保留原内容。另支持只读预览 Excel 与 Word 文档：打开 `.xlsx` / `.xls` / `.xlsm` / `.xlsb` / `.ods` 时显示工作表标签和单元格网格（最多 200 行、100 列，文件上限 20 MB，日期、时间与布尔值转为可读文本）；打开 `.docx` / `.docm` 时提取标题、段落和表格，按文档样式排版（最多 2,000 个内容块，图片不显示）。两种预览顶部都有「用默认应用打开」按钮，文件树右键菜单也新增同一操作；旧版 `.doc` 无法解析，会提示改用默认应用。状态栏最右侧显示本机累计的 token 用量：`↑` 为输入总量（含缓存读取/写入），`↓` 为输出总量；两个数字都以千分位分隔的完整数值显示，悬停或用读屏可确认「输入 / 输出」标签与精确数字。每轮对话结束（包括中断和上下文压缩请求）后用量会累加到 `~/.muxi/muxi.db` 的 `token_usage` 表，所有工作区共用，重启后保留。状态栏分支名右侧还会显示工作区相对 HEAD 的行变更统计：绿色 `+新增行数`、红色 `-删除行数`（包含未跟踪文件的行数），悬停可查看更改文件总数。设置按钮左侧的源代码管理按钮会打开右侧深色面板，采用 JetBrains IDEA 的 Commit 布局：顶部工具条提供收进 Stash、新建文件、放弃全部更改、刷新、全屏与关闭；下方是可滚动的提交列表，分为「更改」和「未跟踪文件」两组，每组标题带全选/半选复选框与文件数，每行复选框决定该文件是否包含在本次提交中（默认包含已跟踪文件、不包含未跟踪文件），行内显示状态字母（`M`、`U`、`A`、`D`、`R`）、文件名与所在目录，悬停行尾可放弃单个文件的更改。底部固定提交区包含「修订上次提交」（Amend）复选框、提交信息输入框（`Ctrl+Enter` 提交）和提交按钮；提交时先把勾选的文件加入暂存区、把已暂存但未勾选的文件移出暂存区，再执行 `git commit -m`（勾选 Amend 时追加 `--amend`，且允许索引为空），成功后清空输入并刷新面板与状态栏。放弃未跟踪文件会先确认，再由后端核对该文件未被 Git 跟踪后删除。全屏模式下左侧仍是提交列表（420 px），右侧是 IDEA 风格的 diff：标签显示「Commit: 文件名」，工具条提供上一处/下一处差异、在编辑器中打开、并排/统一视图切换与字号缩放；并排视图以 HEAD 为基准显示完整文件（`git diff -U1000000 HEAD`），两栏行号对齐、垂直滚动同步，新增、删除、修改行分别着色，未跟踪文件整体显示为新增；两栏之间的操作槽为每处差异显示一个「»」按钮，悬停弹出「还原（Ctrl+Alt+R）」，确认后只把这一处差异恢复成 HEAD 的内容（后端 `git_revert_block` 按行号拼接，保留文件末尾换行），操作槽随滚动、缩放和窗口大小重新对齐；统一视图显示原始 unified diff；差异数量显示在工具条右侧，超长 diff 截断到 4,000 行/2 MB，二进制文件只显示提示。全屏下单击文件切换 diff、双击或点击行内「打开文件」进入编辑器，`Esc` 先退出全屏、再按一次关闭面板。对应后端命令为 `git_stage`、`git_unstage`、`git_discard`、`git_stage_all`、`git_unstage_all`、`git_discard_all`、`git_stash`、`git_diff`、`git_diff_full`、`git_revert_block`、`git_commit` 与 `create_file`。下方「提交图」用彩色泳道显示最近 200 条本地与远程提交（含分支/标签引用、作者和相对时间）。面板打开、保存文件、切换项目或分支后会自动刷新，`Esc` 或 `−` 关闭；非 Git 仓库显示提示。Git 操作全部由后端执行，项目根目录由后端解析。

侧栏中的工作区是项目的容器：点击 Workspaces 标题右侧的 ＋ 只需输入名称即可创建，新工作区一开始没有项目，点击项目列表里的「添加项目」或空状态提示，通过系统原生目录选择框添加一个或多个项目文件夹；项目行悬停时的 × 移除该项目，工作区行的 × 删除整个工作区。每个工作区当前激活一个项目，文件树、文件搜索、编辑器边界和相对路径都以该项目为根。每次提问会自动把工作区内所有项目的路径和文件清单（每个根目录最多 120 项，跳过 `node_modules`、`target`、`dist` 等依赖与构建目录）作为上下文发送给模型，并提示模型把所有项目当作一个产品统一处理。工作区与项目保存在 `~/.muxi/muxi.db`；首次运行新版桌面端时，旧版的工作区与关联项目会自动迁移为「工作区 + 多个项目」（原主项目成为第一个项目，原关联项目成为后续项目），原主项目的对话和回溯记录也会改为按工作区保存，迁移只执行一次。

桌面版的对话与回溯检查点按工作区持久化，在同一工作区内切换项目不会中断，重启后仍可恢复；终端版的回溯检查点只保存在内存中，退出后丢失。桌面版的工作区（含多个项目）使用独立的表结构，与终端版原有的路径列表互不影响，旧数据会在首次启动时自动导入。多文件回溯不是原子操作。桌面版支持多轮对话与项目记忆，但仍不具备完整工具调用和任务执行能力。更多说明见 [桌面版 README](desktop/src-tauri/README.md)。

## 系统要求

- Rust `1.92`
- Windows 11、Linux 或 macOS
- Windows 推荐使用 PowerShell 7 和支持现代终端控制序列的终端，例如 WezTerm 或 Windows Terminal
- 首次构建依赖需要网络访问
- 调用 Anthropic API 时需要可访问对应 API 地址

## 快速开始

### 构建

```sh
cargo build --workspace
```

### 运行

打开当前目录作为工作区：

```sh
cargo run -p muxi -- .
```

打开指定工作区：

```sh
cargo run -p muxi -- path/to/workspace
```

Windows PowerShell 示例：

```powershell
cargo run -p muxi -- E:\path\to\workspace
```

也可以直接运行构建产物：

```sh
./target/debug/muxi
```

Windows：

```powershell
.\target\debug\muxi.exe
```

### CLI 帮助

```sh
cargo run -p muxi -- --help
cargo run -p muxi -- --version
```

CLI 格式：

```text
muxi [WORKSPACE]
```

`WORKSPACE` 省略时默认为当前目录。

## 配置大模型

### 配置文件优先级

Muxi 使用找到的第一个配置文件：

1. 当前工作区下的 `muxi.toml`
2. Claude Code 的配置文件，例如 `C:\Users\Administrator\.claude\settings.json`，也就是 `cc switch` 写入的配置
3. Muxi 自己的全局配置文件

全局配置文件路径：

| 平台 | 优先路径 | 兼容回退 |
|---|---|---|
| Windows | `%USERPROFILE%\.muxi\config.toml` | `%APPDATA%\.muxi\config.toml` |
| Linux | `~/.muxi/config.toml` | `~/.config/.muxi/config.toml` |
| macOS | `~/.muxi/config.toml` | 系统配置目录下的 `.muxi/config.toml` |

工作区配置是**整文件覆盖**，不是字段合并。若工作区存在 `muxi.toml`，Muxi 不再读取 Claude Code 或全局配置；若该文件格式错误，程序会报错退出，不会回退到后面的配置。

如果没有工作区配置，Muxi 会优先读取 Claude Code 的 `settings.json`：

```json
{
  "env": {
    "ANTHROPIC_AUTH_TOKEN": "PROXY_MANAGED",
    "ANTHROPIC_BASE_URL": "http://127.0.0.1:5000",
    "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-4-6"
  }
}
```

这和 `cc switch` 使用的是同一套配置。读取 Claude Code 配置时，Muxi 会使用 `Authorization: Bearer <ANTHROPIC_AUTH_TOKEN>` 认证，并把 `ANTHROPIC_BASE_URL` 当作 Anthropic-compatible 网关地址。

模型选择优先级为：非空 `ANTHROPIC_MODEL` → 非空 `ANTHROPIC_DEFAULT_SONNET_MODEL` → Muxi 内置 Sonnet 模型。CC Switch 的 `ANTHROPIC_DEFAULT_OPUS_MODEL`、`ANTHROPIC_DEFAULT_SONNET_MODEL`、`ANTHROPIC_DEFAULT_HAIKU_MODEL` 是并列的角色映射，并不表示当前选中了哪个角色；Muxi 当前默认使用 Sonnet 角色。对应的 `ANTHROPIC_DEFAULT_*_MODEL_NAME` 只用于界面显示，不会作为 API 请求中的模型 ID。

普通 Claude Code `settings.json` 如果没有完整的 `ANTHROPIC_AUTH_TOKEN` 和 `ANTHROPIC_BASE_URL`，Muxi 会继续查找自己的全局配置；只配置其中一项则会报告配置错误。

没有任何配置文件时，Muxi 使用内置 `mock` provider，不访问网络。

### Anthropic 配置示例

在工作区创建 `muxi.toml`，或创建 Muxi 全局配置 `%USERPROFILE%\.muxi\config.toml`：

```toml
[provider]
kind = "anthropic"
model = "claude-sonnet-5"
base_url = "https://api.anthropic.com"
api_key_env = "ANTHROPIC_API_KEY"
```

字段说明：

| 字段 | 是否必填 | 默认值 | 说明 |
|---|---:|---|---|
| `provider.kind` | 否 | `mock` | 可选值：`mock`、`anthropic` |
| `provider.model` | 否 | `claude-sonnet-5` | 请求使用的模型 ID |
| `provider.base_url` | 否 | `https://api.anthropic.com` | API 地址，可用于兼容网关或代理 |
| `provider.api_key_env` | 否 | `ANTHROPIC_API_KEY` | 保存 API Key 的环境变量名 |

配置使用严格字段校验。未知字段、错误的 `kind`、空模型名或空 API Key 都会导致启动失败并显示原因。

### 设置 API Key

API Key 只从环境变量读取，不应写入 TOML 或提交到 Git。

Windows PowerShell，仅当前终端生效：

```powershell
$env:ANTHROPIC_API_KEY = "sk-ant-..."
```

Windows，持久写入用户环境变量：

```powershell
setx ANTHROPIC_API_KEY "sk-ant-..."
```

`setx` 设置后需要重新打开终端。

Linux/macOS：

```sh
export ANTHROPIC_API_KEY="sk-ant-..."
```

如果使用自定义环境变量名：

```toml
[provider]
kind = "anthropic"
api_key_env = "MY_ANTHROPIC_KEY"
```

### Mock Provider

显式配置 mock：

```toml
[provider]
kind = "mock"
```

Mock 模式不会访问网络，主要用于开发和测试。默认 mock 没有预置文本响应，因此发送消息后通常不会产生模型文本。

## 界面与状态栏

Muxi 界面采用深色终端风格，自上而下分为：

1. **Header**：`✳ Muxi` 标识、模型与 Provider、当前 workspace 路径；有提示/警告时显示 `!! 消息` 行
2. **Workspace Sidebar**（可选，`Alt+O` 开关）：顶部搜索框（`/` 过滤，无占位文字）、workspace 列表；未选中项为整行底色的卡片（`●` 图标 + 名称 + 目录路径，路径过长以 `…` 截断），选中项不带底色
3. **聊天区**：用户消息显示为整行反色的 `> 消息` 栏，模型回复显示在下方
4. **Turn 状态行**：模型运行中显示 `✳ Spinning… (秒数 · ↓ tokens · still thinking)`，结束后显示 `↳ 输入↑ / 输出↓ tokens` 用量
5. **Composer 输入区**：顶部一条分隔线，`>` 提示符后输入（Command 模式为 `:`，添加 workspace 为 `workspace name:`）；`Ctrl+X f` 打开文件搜索与预览窗口
6. **提示行**：`❯❯ 模式名` + 当前模式可用的按键提示，运行中追加 `· turn running`
7. **底部工具栏**：左侧功能 pill 按钮（`i compose`、`C-x f file`、`alt+o sidebar`、`:q quit`），右侧显示 workspace 路径与模型 pill

状态栏示例（模型运行中）：

```text
✳ Spinning… (12s · ↓ 300 tokens · still thinking)
❯❯ INSERT enter send · shift+enter newline · esc normal · turn running
```

模式包括：

| 模式 | 含义 |
|---|---|
| `NORMAL` | Vim 风格普通模式 |
| `INSERT` | 输入模型提示或编辑文件 |
| `COMMAND` | 输入 `:` 命令 |
| `FILE` | 输入需要打开的文件路径 |
| `SIDEBAR` | 焦点在左侧 Workspace Sidebar 列表上 |
| `SEARCH` | Sidebar 搜索框：输入过滤 workspace 列表 |
| `WORKSPACE` | 输入新 Workspace 的显示名称（`Enter` 后弹出系统目录选择框） |

编辑状态下使用终端原生的闪烁竖线光标；退出程序时会恢复用户原本的终端光标样式。

## 快捷键总览

### 全局快捷键

这些快捷键优先于当前模式处理：

| 快捷键 | 功能 |
|---|---|
| `Ctrl+C` | 直接退出 Muxi |
| `Ctrl+X`，然后按 `f` | 打开文件搜索与预览窗口 |
| `Ctrl+W`，然后按 `w` | 在两个 buffer（主窗口 ↔ Workspace Sidebar）之间切换焦点；Sidebar 隐藏时先打开 |
| `Alt+O`（macOS `Cmd+O`） | 打开/关闭 Workspace Sidebar |

`Ctrl+X f` 与 `Ctrl+W w` 是前缀键：先按住修饰键按第一个字母，松开后再按对应字母，不是同时按。前缀后按了其他键会取消前缀，该键仍会被当前焦点窗口处理。

`Alt+O` / `Cmd+O` 是全局快捷键，在任何模式下都生效。多数 macOS 终端不会把 `Cmd` 组合键转发给程序，此时可尝试 `Option+O`；Windows 与 Linux 使用 `Alt+O`。

`Ctrl+C` 当前会退出整个程序，不是取消当前模型请求。

### Workspace Sidebar

按 `Alt+O`、`t t` 或 `Ctrl+W w` 打开 Workspace Sidebar。Sidebar 与主窗口是两个 buffer：`Ctrl+W w` 在两者之间切换焦点（Vim `C-w w` 风格）；`Alt+O` / `t t` 开关侧栏——Sidebar 聚焦时再按 `t t` 同样会关闭它。Sidebar 列出所有已添加的 workspace（显示名称与目录路径），所有模型请求与文件操作只在**当前激活**的 workspace 下进行（Header 与状态栏显示激活路径）。

Sidebar 聚焦时的按键：

| 按键 | 功能 |
|---|---|
| `j` / `k`（或方向键） | 上下移动选择 |
| `t`，然后 `t` | 关闭 Workspace Sidebar（双键开关，等价 `Alt+O`） |
| `/` | 进入搜索框：输入即过滤列表，方向键或 `Ctrl+J` / `Ctrl+K` 选择，`Enter` 激活，`Esc` 清空并返回 |
| `Enter` | 激活选中的 workspace |
| `a` | 添加 workspace：先输入显示名称，`Enter` 后弹出系统原生目录选择框选择文件夹（`Esc` 取消） |
| `d` | 从列表移除选中的 workspace |
| `Esc` | 退出 Sidebar 焦点（Sidebar 保持显示） |
| `Alt+O` | 关闭 Sidebar |

添加 workspace 的流程：

1. 按 `Alt+O` 打开 Sidebar，按 `a`
2. 输入 workspace 的显示名称（显示在 Sidebar 列表中），按 `Enter`
3. Muxi 暂时挂起终端界面，弹出系统原生目录选择框（Windows 使用 `FolderBrowserDialog`，macOS 使用 `choose folder`，Linux 使用 `zenity`/`kdialog`）
4. 选择项目目录后，Muxi 恢复界面，Sidebar 中显示刚输入的名称并自动激活该 workspace

规则：

- Workspace 列表持久化在 `SQLite` 数据库 `%USERPROFILE%\.muxi\muxi.db`（Linux/macOS 为 `~/.muxi/muxi.db`），按插入顺序存储 `name` + `path` 条目
- 旧版 `workspaces.toml`（`[[workspaces]]` 表数组或更早的纯路径列表）会在启动时自动导入数据库，然后改名为 `workspaces.toml.imported` 归档
- 搜索框按名称或路径的不区分大小写子串过滤；无匹配时 `Enter` 不会激活任何条目
- 启动时命令行传入的 workspace 会自动加入列表（名称取目录名）并激活
- 添加时所选路径必须是一个已存在的目录；重复添加相同目录会直接跳转到已有条目
- 模型请求运行期间（`busy`）锁定 workspace 切换、删除与激活，保证请求只在发起时所在的 workspace 内操作
- 切换 workspace 时会关闭当前打开的文件 Buffer（旧文件不在新 workspace 边界内）
- 至少保留一个 workspace，最后一个不可删除

### Normal 模式：聊天界面

| 按键 | 功能 |
|---|---|
| `i` | 进入 Insert 模式，编辑 Composer |
| `:` | 进入 Command 模式 |
| `t`，然后 `t` | 打开/关闭 Workspace Sidebar（Vim 双键风格，等价 `Alt+O`） |
| `Ctrl+W`，然后 `w` | 主窗口 ↔ Sidebar 切换焦点（Sidebar 隐藏时先打开） |
| `Ctrl+X f` | 打开文件 |
| `Alt+O` | 打开/关闭 Workspace Sidebar（进入 Sidebar 聚焦） |
| `q` | 无操作；退出必须使用 `:q` |
| `h` / `j` / `k` / `l` | 当前仅显示方向提示，尚未连接到聊天视图导航 |

### Insert 模式：Composer

| 按键 | 功能 |
|---|---|
| 普通字符 | 在 Composer 末尾输入文字 |
| `Backspace` | 删除最后一个字符或换行符 |
| `Shift+Enter` | 插入换行 |
| `Enter` | 发送当前消息 |
| `Esc` | 返回 Normal 模式 |

发送消息时：

- 空白内容不会发送
- 内容首尾空白会被移除
- 输入框和上一条回复会被清空
- 状态变为 `busy`
- 回复以流式增量显示在 Primary buffer 中
- 同一时间只允许运行一个模型请求
- 正在请求时再次发送会保留输入，并显示 `A turn is already running.`
- 发送后仍停留在 Insert 模式

### File 模式

按 `Ctrl+X f` 打开当前 Workspace 的文件查找窗口：顶部预览选中文件，中间列出匹配路径，底部输入搜索条件。输入时按路径进行不区分大小写的模糊匹配。

| 按键 | 功能 |
|---|---|
| 普通字符 | 输入搜索条件 |
| `Backspace` | 删除最后一个字符 |
| `↑` / `↓` | 选择匹配文件，预览随之更新 |
| `Ctrl+J` / `Ctrl+K` | 向下 / 向上选择匹配文件 |
| `Enter` | 打开选中的文件；没有匹配时不执行操作 |
| `Esc` | 关闭查找窗口 |

索引只包含当前 Workspace 内的普通文件，不跟随符号链接，跳过 `.git` 和 `target` 目录；最多索引 20,000 个文件、遍历 5,000 个目录，达到上限时状态栏会提示。预览最多读取 16 KiB，二进制或非 UTF-8 内容不显示预览。只能打开可按 UTF-8 解码的文本文件。

### Normal 模式：文件 Buffer

| 按键 | 功能 |
|---|---|
| `h` | 光标左移一个字符 |
| `j` | 光标下移一行 |
| `k` | 光标上移一行 |
| `l` | 光标右移一个字符 |
| `i` | 进入文件 Insert 模式 |
| `:` | 进入 Command 模式 |
| `Ctrl+X f` | 打开另一个文件并替换当前 Buffer |
| `t`，然后 `t` | 打开/关闭 Workspace Sidebar |
| `Ctrl+W`，然后 `w` | 主窗口 ↔ Sidebar 切换焦点 |
| `Alt+O` | 打开/关闭 Workspace Sidebar |

上下移动时，光标列会被限制在目标行实际长度内。

### Insert 模式：文件 Buffer

| 按键 | 功能 |
|---|---|
| 普通字符 | 在文件光标位置插入字符 |
| `Enter` | 在光标处拆分当前行并进入下一行 |
| `Backspace` | 删除前一个字符；行首时与上一行合并 |
| `Esc` | 返回 Normal 模式 |

当前文件编辑器支持 Unicode 字符索引和中文等宽字符的基本光标定位。

## 文件 Buffer

### 打开文件

例如打开项目 README：

1. 按 `Ctrl+X`
2. 松开后按 `f`
3. 输入 `README.md`
4. 按 `Enter`

打开后，Primary buffer 会显示文件路径和文本内容。

### Relative number

文件左侧使用类似 Vim `relativenumber` 的相对行号：

```text
2  第一行
1  第二行
0  当前光标行
1  第四行
2  第五行
```

当前行固定显示 `0`，其他行显示与当前行的距离。

### 保存和关闭

保存当前文件：

```text
:w
```

关闭当前文件 Buffer：

```text
:bd
```

保存并退出：

```text
:wq
```

> 当前没有 dirty 标记或未保存确认。`:bd`、`:q`、`Ctrl+C` 以及打开另一个文件都可能丢失未保存内容。

## Rewind 回滚

类似 Claude Code 的 `/rewind`：每次发送提示词都会生成一个**检查点**，记录发送前的对话状态，以及从该点开始 TUI 保存过的每个文本文件的修改前后内容。命令模式输入 `:rewind` 打开回滚菜单：

| 按键 | 功能 |
|---|---|
| `↑` / `↓`（或 `k` / `j`） | 选择要回滚到的检查点；`(current)` 为当前位置，回车直接关闭菜单 |
| `Tab` / `←` / `→` | 切换恢复目标：`code + conversation` / `code only` / `conversation only` |
| `Enter` | 恢复到所选检查点之前的状态 |
| `Esc` | 取消 |

每个检查点显示提示词和 `N files changed +a -d` 统计（相对当前状态）。

规则：

- 恢复代码会把所选检查点之后每个被跟踪文件写回当时的磁盘内容，并丢弃其后的检查点历史
- 恢复对话会把聊天视图回退到该提示词发送之前（当前架构只有单轮对话，即清空该轮及之后的提问与回复）
- 正在运行 turn 时锁定回滚；回滚到被跟踪文件会同时关闭内容一致且已保存的文件 Buffer
- 文件在最后一次被跟踪写入后又被外部修改时，回滚会拒绝并列出冲突文件（**绝不覆盖外部修改**）；文件 Buffer 有未保存编辑时同样拒绝
- 只有经 TUI `:w` 保存的 UTF-8 文本文件被跟踪；检查点仅在第一条消息之后生成，最多保留 50 个
- 多文件恢复不是原子操作：某个文件写入失败时后续文件不再继续，再次回滚会因磁盘不匹配而报告冲突

## 命令模式

Normal 模式按 `:` 进入。输入命令后按 `Enter` 执行，按 `Esc` 取消。

| 命令 | 功能 |
|---|---|
| `:q` | 退出 Muxi |
| `:quit` | 同 `:q` |
| `:w` | 保存当前文件 |
| `:write` | 同 `:w` |
| `:wq` | 保存当前文件后退出 |
| `:bd` | 关闭当前文件 Buffer |
| `:close` | 同 `:bd` |
| `:rewind` | 打开 Rewind 回滚菜单（见下文） |
| `:help` | 显示命令摘要 |
| `:task` | 显示任务视图占位提示；任务视图尚未实现 |

注意：

- 普通模式下直接按 `q` 不退出
- `:q` 不检查未保存修改
- `:bd` 不检查未保存修改
- `:wq` 当前即使保存失败也会继续退出
- 命令暂不支持参数，例如尚无 `:e path`

## Anthropic 请求行为

当前 Anthropic 适配器直接调用 Messages API：

```text
POST {base_url}/v1/messages
```

请求包含：

- 工作区/全局 Anthropic 配置使用 `x-api-key`；从 CC Switch 配置导入时使用 `Authorization: Bearer`
- `anthropic-version: 2023-06-01`
- 配置的模型 ID
- `stream: true`
- 固定 `max_tokens: 4096`
- 终端版把当前 Composer 内容作为唯一一条 `user` 消息；桌面版发送工作区的历史消息与当前提问，并把模式指令、工作区多项目上下文和 `CLAUDE.md` 记忆作为顶层 `system` 参数

当前能处理的 SSE 事件：

- `message_start`
- 文本 `content_block_delta`
- `message_delta`
- `message_stop`
- `error`

SSE 解码支持 LF、CRLF、CR、任意网络 chunk 边界和跨 chunk UTF-8。`message_delta` 记录 Token 用量和 stop reason，只有后续 `message_stop` 才完成本轮；若连接提前结束、事件损坏或 provider 未发送终态，Muxi 会显示失败并恢复为 Idle，已经收到的部分回复会保留。`max_tokens`、`tool_use`、`pause_turn`、`refusal` 和上下文窗口耗尽也会显示对应原因。

Muxi 不执行工具调用。部分兼容网关（例如 DeepSeek 系列模型）会把工具调用语法当作普通文本输出，例如 `<｜｜DSML｜｜ calls>`、`<｜｜DSML｜｜ invoke>`、`<｜｜DSML｜｜ parameter>` 标记块。解码器会在流式文本中过滤完整标记块（包括被网络 chunk 拆开的情况），发送历史消息和显示已保存对话前也会再次清理；系统提示词同时声明当前客户端没有工具可用，并要求模型直接以纯文本回答。旧版本已保存的标记不会被改写，只会在显示和后续请求中被过滤。

HTTP 请求超时固定为 300 秒。

## Workspace 结构

```text
crates/
├── muxi/           # 可执行程序、CLI、配置加载与运行时组装
├── muxi-core/      # 任务领域模型、阶段状态机和确定性 reducer
├── muxi-provider/  # Provider 接口、MockProvider、Anthropic SSE 适配器
├── muxi-store/     # SQLite 存储：事件日志、workspace 持久化、内容寻址存储（CAS）
├── muxi-tools/     # Workspace 路径边界、安全文件读取和 BLAKE3 哈希
└── muxi-tui/       # Ratatui UI、模式输入、模型流式展示和文件编辑器
```

### `muxi`

- 解析 `muxi [WORKSPACE]`
- 加载工作区或全局配置
- 创建 Mock 或 Anthropic Provider
- 启动 TUI

### `muxi-core`

包含任务模型与阶段状态机，例如：

- Draft
- Analysis
- Planning
- AwaitingPlanApproval
- Executing
- Verifying
- Reviewing
- Completed
- WaitingForUser
- WaitingForPermission
- Paused
- Cancelled
- Failed
- Recovery

该状态机目前还没有完整接入 TUI 用户流程。

### `muxi-provider`

提供统一的流式接口和事件：

- Started
- TextDelta
- ThinkingDelta
- ToolCall
- Usage
- Finished

当前端到端可用的是文本流式回复和 Token 用量；Thinking、Tool use 和 Refusal 详情尚未完整接入 UI。

### `muxi-store`

包含：

- SQLite 事件追加和 reducer 重放
- `WorkspaceStore`：Sidebar workspace 列表的 SQLite 持久化（`~/.muxi/muxi.db`），含旧 `workspaces.toml` 导入解析；桌面版使用同一数据库中的「工作区分组 + 多项目」表，并在首次启动时把旧路径列表与关联项目自动迁移
- 使用 BLAKE3 内容哈希的 CAS
- 临时文件后重命名的内容提交方式

Workspace 列表已由主程序使用；事件日志和 CAS 仍未接入，程序重启不会恢复 TUI 会话。

### `muxi-tools`

包含：

- Workspace 根路径规范化
- 拒绝绝对路径与工作区逃逸
- UTF-8/二进制文件读取
- BLAKE3 内容哈希

TUI 文件选择器只索引当前 Workspace 内的文件，打开时使用 `muxi-tools::Workspace` 检查路径边界。

## 开发与验证

### 格式检查

```sh
cargo fmt --check
```

### Clippy

```sh
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

### 测试

```sh
cargo test --workspace --all-features
```

### Release 构建

```sh
cargo build --workspace --release
```

### 完整检查

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --workspace --release
```

CI 会在 Windows、Ubuntu 和 macOS 上运行检查。

真实 Anthropic API 请求不会进入默认测试套件，避免测试产生外部费用。

## 当前限制

### 模型交互

- 终端版仅支持单轮请求，不携带历史消息；桌面版按工作区保存并发送多轮历史，超过阈值时自动压缩
- 终端版不支持 System prompt 配置；桌面版会自动加入模式指令、项目上下文与 `CLAUDE.md` 记忆
- 不支持通过 TOML 修改 `max_tokens`、timeout、temperature 等参数
- 没有请求重试或指数退避
- 没有工具调用循环；模型输出的工具调用标记会被过滤，而不是执行
- 没有 Prompt caching
- 没有多模态输入
- 没有从 UI 单独取消当前请求的快捷键
- 同一时间只允许运行一个请求
- AI 回复的 Markdown 渲染是轻量实现：支持标题、列表、表格、代码块等常用语法，不支持引用式链接、脚注、定义列表和复杂嵌套强调；回复中的原始 HTML 一律按文字显示
- 回复状态行的时长按秒取整，计时包含模型请求前后的本地处理时间；持久化之前写入的历史消息没有时间戳，不显示状态行；实时 token 数依赖 provider 的 usage 事件，网关不返回用量时只显示时长，完成状态行不保留 token 数

### 文件编辑器

- 一次只能打开一个 Buffer
- 仅支持 UTF-8 文本文件
- 无撤销/重做
- 无搜索、复制粘贴、Visual 模式、语法高亮和自动缩进
- 尚未实现 `dd`、`yy`、`p`、`w`、`b` 等完整 Vim 操作
- 长文件没有滚动视口，超出可视范围的内容会被裁剪
- 无未保存状态和关闭确认
- 打开新文件会替换旧 Buffer
- 保存会统一用 `\n` 重写文本，不能可靠保留原始 CRLF 和文件末尾换行
- Sidebar 列表没有滚动，workspace 数量多时超出部分会被裁剪

### 任务与存储

- `:task` 仍是占位命令
- 任务状态机尚未接入 TUI
- SQLite 事件日志和 CAS 尚未由主程序使用
- 终端版重启后 workspace 列表从 `muxi.db` 恢复，但消息、打开文件、光标和任务状态不恢复；桌面版会恢复每个工作区的 AI 对话
- Rewind 检查点只存在内存中，程序重启后丢失；终端版对话只有单轮，恢复对话即清空该轮内容，桌面版的对话恢复会截断该检查点之后的已存消息

### 0.1 明确不包含

- LSP
- MCP
- 插件运行时
- Headless 模式
- 多模态输入
- 完整 Vim 兼容

## 路线图

后续计划包括：

- 将任务状态机接入 TUI
- 多轮模型对话和会话恢复
- Provider 工具调用循环
- Workspace 安全读写与 Hash Guard 编辑
- Shell 与 Git 检查
- 权限确认和计划审批
- 文件滚动、多个 Buffer、Dirty 状态与撤销/重做
- 更完整的 Vim 操作
- 验证和评审流程

## 许可证

本项目可任选以下许可证使用：

- Apache License 2.0
- MIT License
