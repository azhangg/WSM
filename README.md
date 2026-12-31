# WSM // NEON SERVICE GRID

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

> 赛博朋克风格的 Windows 服务管理器 —— 用 Rust 从零直绘 GPU 界面（winit + wgpu/DX12 + 自研 SDF / Compute 粒子 / HDR Bloom 管线），
> 服务管理能力对标 [NSSM](https://nssm.cc/)：把任意可执行文件包装成 Windows 服务，并提供崩溃自动重启、退出节流、日志重定向与轮转、停止序列、环境变量、优先级/亲和性、钩子等完整宿主能力。

![概览](docs/screenshots/02-overview.png)

| 空状态 | 安装向导 |
| --- | --- |
| ![空状态](docs/screenshots/01-empty.png) | ![安装向导](docs/screenshots/05-install-1.png) |

| 运行配置 | 实时日志 |
| --- | --- |
| ![运行配置](docs/screenshots/03-config.png) | ![日志](docs/screenshots/04-logs.png) |

| 卸载确认 | 编辑基础属性 |
| --- | --- |
| ![确认](docs/screenshots/07-confirm.png) | ![编辑](docs/screenshots/08-edit.png) |

---

## 特性

### 视觉与交互（全部自研，无 GUI 框架）

- **GPU 直绘**：winit + wgpu 24，Direct3D 12 优先（Vulkan 兜底）。每帧 5 个 pass：动态背景 → Compute 粒子 → SDF 矢量 UI → 字形图集文本 → Bloom 链 + 合成后处理。
- **粒子动效**：8192 个 GPU 粒子的计算着色器模拟——环境尘埃（鼠标排斥扰动）、高速数据流、以及操作/选中/部署时触发的爆发火花（三色霓虹）。Bloom 让高亮元素发光。
- **后处理**：HDR `Rgba16Float` 场景 + 4 级高斯 Bloom、色散、故障切片（操作/切换时触发 glitch）、扫描线、胶片颗粒、暗角。
- **自研 UI 控件**：圆角渐变卡片、霓虹描边/光晕按钮、文本输入（光标、选区、复制粘贴、中文 IME 预编辑/提交）、复选框、分段选择器、步进器、滚动区（滚轮 + 滚动条拖拽）、虚拟列表、日志查看器、Sparkline、模态弹窗、Toast。
- **无边框窗口**：`WM_NCHITTEST` 子类化，标题栏原生拖动 / 双击最大化 / Aero Snap，边缘拖拽缩放，自绘窗口按钮。
- **字体**：Audiowide（品牌字）、Rajdhani（标题/标签）、Share Tech Mono（等宽/日志），中文回退系统微软雅黑；字体均为 OFL，随仓库附带许可。

### 服务管理（对标 NSSM）

| 能力 | 说明 |
| --- | --- |
| 将任意 exe 安装为服务 | 服务 `BinPath` 指向 `wsm-host.exe run "<服务名>"`，宿主拉起并守护目标进程 |
| 启动 / 停止 / 重启 / 暂停 / 继续 | 对原生服务同样可用（按服务是否接受 PAUSE 控制） |
| 退出动作 | 默认动作 + 按退出码覆盖：`restart / ignore / exit` |
| 崩溃重启与节流 | 进程在节流窗口（默认 1500ms）内退出视为异常退出；关闭退避时等待固定“初始重启延迟”（默认 1500ms）后重启，稳定运行后退出则立即重启 |
| 异常退出指数退避 | **默认开启**：异常退出（退出码非 0 或运行不足节流窗口）后按 `初始延迟 × 倍率^连续异常次数` 递增等待（默认 1.5s → 3s → 6s … 上限 60s），连续稳定运行超过“稳定重置”时长后计数清零；启动失败同样退避重试；可在运行配置 / 安装向导 / CLI 中调整或关闭 |
| 停止序列 | 控制台信号 → 关闭窗口 `WM_CLOSE` → 线程 `WM_QUIT` → 强制终止（Job Object 连子孙进程一起清理），各步可开关并带独立超时 |
| 日志重定向 | stdout / stderr / stdin；按大小（MB）或定时（秒）轮转，可在线轮转、保留 N 份、每行加时间戳；默认写到 `C:\ProgramData\WSM\logs\<服务名>\` |
| 进程属性 | 工作目录、参数、附加环境变量（**多行文本编辑框，一行一个 `KEY=VALUE`**，支持 `#` 注释与多行粘贴）、优先级（Idle…Realtime）、CPU 亲和掩码 |
| 钩子 | pre-start / post-start / pre-stop / post-stop（`cmd /C` 执行，30s 超时） |
| 服务属性 | 显示名、描述、启动类型（自动/手动/禁用/系统/引导，自动支持延迟启动）、运行账户（LocalSystem 或自定义账户+密码）、依赖 |
| 进程树清理 | Job Object `KILL_ON_JOB_CLOSE`，宿主退出/子进程崩溃都不会留下孤儿进程 |
| 运行时遥测 | 宿主 PID / 应用 PID、运行时长、自动重启次数、上次退出码与时间、CPU%/内存曲线（按进程采样） |
| 实时日志 | 界面内查看 stdout / stderr / 合并 / 宿主日志，关键字过滤、自动滚动、行号、错误高亮 |
| 原生服务 | 可查看全部服务、启停重启暂停；可编辑显示名/描述/启动类型/账户/依赖；**不提供删除原生服务，也不修改其 binPath** |
| 内置 CLI | `wsm.exe` 无参数进入 GUI；带参数则作为 NSSM 风格命令行 |

---

## 架构

```
WSM/
├─ crates/
│  ├─ wsm-core/    共享内核：SCM 封装、注册表配置、运行时状态文件、进程采样、CLI 实现
│  ├─ wsm-host/    wsm-host.exe：Windows 服务宿主（ServiceMain + 子进程守护）
│  └─ wsm/         wsm.exe：GUI（自研 GPU 渲染 + UI）+ 内置 CLI
│     ├─ gfx/      wgpu 管线与 WGSL：sdf / text / bg / particles / post / composite
│     ├─ fonts.rs  fontdue 字形光栅化、图集、布局（中英回退）
│     ├─ ui/       UI 上下文、图元、控件库
│     ├─ screens*.rs  标题栏/侧栏/详情/概览/配置/日志/弹窗/Toast
│     ├─ view.rs   界面状态（数据、草稿表单、toast、命令）
│     ├─ backend.rs 后台线程：SCM 轮询、详情/日志采样、动作执行
│     ├─ app.rs    winit 事件循环、输入翻译、命令分发、渲染调度
│     └─ platform.rs 提权、剪贴板、Explorer、WM_NCHITTEST、控制台附加
├─ tools/
│  ├─ test-child/  测试用子进程（心跳日志、定时崩溃、响应 Ctrl+Break、忽略 Ctrl+C）
│  ├─ ui_smoke.ps1 交互冒烟测试（SendInput 驱动真实窗口：搜索/选行/改配置/保存）
│  └─ ui_install_test.ps1 安装向导端到端测试（填表 → 部署 → 校验服务）
├─ assets/fonts/   打包字体与 OFL 许可
└─ docs/screenshots/
```

**运行时模型**

```
wsm.exe (GUI / CLI，需要管理员)
   │  SCM API + 注册表/状态文件
   ├─ services.exe (SCM) ──启动──▶ wsm-host.exe run "<服务名>"
   │                                   │ CreateProcess + 管道 + Job Object
   │                                   ▼
   │                             被托管程序 (app.exe)
   └─ C:\ProgramData\WSM\state\<服务名>.json   宿主写入的运行时状态
      C:\ProgramData\WSM\logs\<服务名>\*.log    stdout / stderr / host.log
```

- 宿主配置：`HKLM\SYSTEM\CurrentControlSet\Services\<服务名>\Parameters` 下的 `Wsm` 值（JSON，`HostConfig` 结构）。GUI/CLI 修改后写入，**重启服务后生效**。
- 宿主配置缺失或无法解析时，宿主上报失败退出并写入 `config_error`，不会静默吞掉。
- GUI 始终以管理员运行：未提权时用 `runas` 自动重新拉起自己（触发 UAC）。
- UI 线程只负责输入与渲染；SCM 枚举（约 1.3s 轮询）、详情查询、日志尾部读取、进程采样与耗时动作都在后台线程，通过 channel 回传。

---

## 快速开始

### 构建

需要：Windows 10/11 x64、Rust 工具链（stable，MSVC 目标）、MSVC 链接器与 Windows SDK 导入库、联网（首次拉取 crates）。

```powershell
cargo build --release -p wsm -p wsm-host -p wsm-test-child
# 产物：target\release\wsm.exe、wsm-host.exe、wsm-test-child.exe
powershell -File scripts\package.ps1   # 可选：组装 dist\ 目录（含字体与文档）
```

> **本机工具链说明**：该机器常规 Visual Studio 安装未带 MSVC C++ 工具集，但随 VS 附带的 `ScopeCppSDK` 包含完整的 `link.exe` 与 Windows SDK 导入库。
> 仓库已通过 `.cargo/config.toml` 把 `linker` 指向它并设置 `LIB/INCLUDE`，因此 `cargo build` 开箱即用（路径不同时请改该文件）。
> 如果本机已有正常 VS Build Tools，删除 `.cargo/config.toml` 中对应配置即可。

### 运行

```powershell
.\target\release\wsm.exe                      # 启动 GUI（UAC 提示后进入）
.\target\release\wsm.exe --screenshot out.png # 离屏渲染一帧保存 PNG（调试/验收用）
.\target\release\wsm.exe --demo-select <服务名> --demo-tab 1 --screenshot out.png  # 脚本化预览指定状态
```

`wsm.exe` 是 GUI 子系统程序；CLI 输出请通过管道或 `cmd /c` 获取：

```powershell
.\target\release\wsm.exe list | Select-Object -First 10
.\target\release\wsm.exe install MyDaemon C:\tools\daemon.exe --serve --spam 500 --display "我的守护进程" --desc "由 WSM 托管"
.\target\release\wsm.exe start MyDaemon
.\target\release\wsm.exe status MyDaemon
.\target\release\wsm.exe tail MyDaemon stdout 40
.\target\release\wsm.exe config MyDaemon
.\target\release\wsm.exe set MyDaemon exit-default ignore
.\target\release\wsm.exe set MyDaemon throttle-ms 3000
.\target\release\wsm.exe set MyDaemon restart-delay-ms 1500
.\target\release\wsm.exe set MyDaemon backoff on
.\target\release\wsm.exe set MyDaemon backoff-factor 2
.\target\release\wsm.exe set MyDaemon backoff-max-ms 60000
.\target\release\wsm.exe set MyDaemon backoff-reset-ms 60000
.\target\release\wsm.exe set MyDaemon env MODE=prod
.\target\release\wsm.exe edit MyDaemon --display "新名字" --desc "新描述" --delayed on
.\target\release\wsm.exe restart MyDaemon
.\target\release\wsm.exe stop MyDaemon
.\target\release\wsm.exe remove MyDaemon
```

> `install` 的选项需写在程序参数之前；程序参数写在 `--` 之后或直接跟在路径后面。
> `wsm-host.exe` 也内置同样的 CLI 便于调试：`wsm-host.exe cli list`。

**命令不带参数时直接打开对应的 GUI 页面**（不再只打印用法错误）：

```powershell
.\target\release\wsm.exe install      # 打开 GUI 并直接弹出「部署宿主服务」向导
.\target\release\wsm.exe edit         # 打开 GUI 并编辑列表首个服务
.\target\release\wsm.exe edit Appinfo # 打开 GUI、选中 Appinfo 并弹出编辑弹窗
.\target\release\wsm.exe gui          # 只打开 GUI 主窗口
.\target\release\wsm.exe status       # 其它缺少参数的命令同样只打开 GUI 主窗口
```

带完整参数的原有 CLI 写法（如 `install <名> <exe> ...`、`edit <名> --desc ...`、`config <名>`）保持原样。

### GUI 使用

- **左侧栏**：搜索（`Ctrl+F` 自动聚焦，实时过滤）、筛选芯片（全部/运行中/已停止/宿主服务）、服务列表（状态灯运行中呼吸、切换中旋转弧、选中高亮 + 粒子）。
- **详情页**：服务名称左侧的**返回按钮**（← 矢量箭头）可清空当前选中并回到主页，即可使用主页的「＋ 部署新服务」入口（任意页面也可按 `Ctrl+N`）；标题与徽标（HOSTED/NATIVE、启动类型、账户）、状态胶囊、PID/运行时长/重启次数/下次重试倒计时（重启等待期间显示 `NEXT RETRY`）/退出码、操作按钮（启动/停止/暂停/重启/卸载，按状态自动禁用；停止与卸载有确认弹窗）。
  - **概览**：运行时长、自动重启、上次退出码、CPU/内存四张统计卡；服务身份卡（可复制路径）；运行时遥测（宿主/应用 PID、Sparkline 曲线）；运行配置摘要（含退避策略）；日志尾部。
  - **运行配置**（仅宿主服务）：启动（含**多行环境变量编辑框**：一行一个 `KEY=VALUE`，`#` 开头为注释，空行忽略，支持回车换行、上下键移动、Ctrl+A/C/V）、退出与重启（默认退出动作、节流窗口、初始重启延迟、按退出码覆盖、**指数退避开关 / 倍率步进器 / 退避上限 / 稳定重置时长**）、停止方式、日志与轮转、生命周期钩子；修改后点“保存配置”，重启服务生效；字段有完整校验（数字、环境变量行号定位报错、退出码规则、至少一种停止方式等）。
  - **日志**：STDOUT/STDERR/合并/宿主日志切换、关键字过滤、自动滚动、行号、错误/警告着色、打开日志目录。
- **部署宿主服务向导**：① 程序与身份（服务名、显示名、描述、可执行文件 + 文件选择框、参数、工作目录、启动类型与延迟、账户）→ ② 退出、退避与日志（默认退出动作、指数退避开关/倍率/上限/稳定重置、节流与初始延迟、日志路径、轮转/时间戳、是否立即启动、**多行环境变量编辑框**）→ ③ 确认摘要 → 部署。完成后自动选中新服务并弹出成功 Toast。点「浏览…」时原生文件选择框在独立线程打开，界面持续渲染；在文件框里按 Esc/Enter 只作用于文件框，不会关闭部署向导。
- **编辑基础属性**：显示名、描述、依赖、启动类型（含延迟自动）、运行账户；适用于宿主服务与原生服务。
- **快捷键**：`Ctrl+N` 部署新服务、`Ctrl+F` 搜索、`F5` 刷新、`↑/↓` 切换服务、`Esc` 关闭弹窗/取消聚焦；输入框支持 `Ctrl+A/C/V`、左右/Home/End、Backspace/Delete；多行编辑框另支持 Enter 换行、上下键跨行；中文输入法支持预编辑与提交。

---

## 宿主配置项（`HostConfig`）

| 字段 | 含义 | 默认值 |
| --- | --- | --- |
| `app_path` / `app_args` / `app_dir` | 程序路径、参数、工作目录 | 必填 / 空 / 空（程序所在目录） |
| `env` | 附加环境变量（`KEY=VALUE` 列表；界面为多行编辑框，一行一个），覆盖同名继承变量 | 空 |
| `priority` | 0 正常, 1 空闲, 2 低于正常, 3 高于正常, 4 高, 5 实时 | 0 |
| `affinity_mask` | CPU 亲和掩码（0 = 全部处理器） | 0 |
| `exit_default` / `exit_overrides` | 退出动作及按退出码覆盖 | `restart` / 空 |
| `throttle_ms` / `restart_delay_ms` | 节流窗口 / 初始重启延迟（退避基数；关闭退避时快速退出的固定延迟） | 1500 / 1500 |
| `backoff` / `backoff_factor` | 异常退出指数退避开关 / 倍率（2–10） | 开 / 2 |
| `backoff_max_ms` / `backoff_reset_ms` | 单次退避延迟上限（毫秒）/ 稳定运行多久后清零退避计数（毫秒） | 60000 / 60000 |
| `stop_console` / `stop_window` / `stop_thread` / `stop_terminate` | 停止序列开关 | 全开 |
| `stop_console_ms` / `stop_window_ms` / `stop_thread_ms` | 各步骤等待超时 | 3000 / 2000 / 2000 |
| `stdout_path` / `stderr_path` / `stdin_path` | 标准流重定向（空 = 丢弃 / 无输入） | `%ProgramData%\WSM\logs\<svc>\stdout.log` / `stderr.log` / 空 |
| `rotate` / `rotate_online` / `rotate_bytes` / `rotate_seconds` / `rotate_keep` | 轮转开关、在线轮转、按大小（字节）、按时间（秒，0 关）、保留份数 | 开 / 开 / 4MB / 0 / 5 |
| `log_timestamps` | 每行日志添加本地时间戳前缀 | 开 |
| `hooks.pre_start` / `post_start` / `pre_stop` / `post_stop` | 生命周期钩子命令 | 空 |

---

## 行为说明与已知限制

- **控制台停止信号**：子进程以 `CREATE_NEW_PROCESS_GROUP` 启动，该标志会屏蔽 Ctrl+C 投递，因此“控制台信号”实际发送 `CTRL_BREAK_EVENT` 给子进程组（对 Go / Rust ctrlc / .NET / Node 等控制台程序均表现为终止请求），宿主自身忽略该信号。窗口程序随后走 `WM_CLOSE` / `WM_QUIT`，最后 Job 强制终止兜底。
- **在线轮转**：`rotate_online = on` 在写入时检查并轮转；关闭后仅在子进程退出时轮转。轮转文件命名为 `<名称>.<时间戳>.<扩展名>`，超出保留份数时删除最旧的。
- **无 SCM 恢复动作**：安装时不设置 Windows 服务恢复策略，由宿主自己决定 `restart/ignore/exit` 语义（`exit` 以服务专属退出码报错停止，`ignore` 报成功）。
- **指数退避**：`backoff = on` 时，`Restart` 动作下仅对“异常退出”（退出码非 0 或运行时长小于 `throttle_ms`）施加退避：第 n 次连续异常退出后等待 `min(restart_delay_ms × backoff_factor^n, backoff_max_ms)`（n 从 0 开始，默认 1.5s → 3s → 6s → 12s … 封顶 60s）；等待期间收到停止请求会立即中断；一次运行达到 `backoff_reset_ms` 或正常退出（退出码 0 且超过节流窗口）会把计数清零。启动失败（如 exe 被删除）同样按异常退出退避重试。旧版配置 JSON 没有这些字段时按默认值（开启、×2、60s、60s）加载。`backoff = off` 时保持旧行为：快速退出固定等待 `restart_delay_ms`，稳定退出立即重启。
- **注册表**：使用自有 `Parameters\Wsm` JSON 值，不读取/写入 NSSM 的注册表值；不支持直接导入 NSSM 配置。
- **不提供**：原生服务删除/修改 binPath、服务列表导出、事件日志集成（计划中的 P2 项）、多语言切换。
- **显卡**：需要 Direct3D 12（或 Vulkan 兜底；本机 Intel 核显的 Vulkan 驱动在创建后处理管线时崩溃，因此默认优先 DX12）。`WSM_BACKEND=dx12|vulkan|gl` 可强制后端。窗口最小化时暂停渲染。
- **GPU 预算**：针对入门核显设计——固定 8192 粒子、半分辨率起的 4 级 Bloom；在 Intel UHD 630 上实测稳定约 60 FPS（标题栏右下角状态栏显示实时 FPS）。
- **CLI 输出**：`wsm.exe` 为 GUI 子系统，直接双击或在控制台单独运行 CLI 不会占用控制台；请用管道（`| more` 或 `> out.txt`）或在 `cmd /c` 中执行以读取输出。
- **权限**：GUI 所有修改操作都需要管理员；未提权运行时自动请求 UAC。停止/删除关键系统服务被系统拒绝时会在界面显示 Win32 错误原因。
- **安装位置**：服务通过绝对路径引用 `wsm-host.exe`，移动程序目录后已安装的服务将无法启动（与 NSSM 相同），请重新安装服务。

---

## 测试

```powershell
cargo test --workspace            # 10 个单元测试：退出策略、配置 JSON 往返、表单校验、服务名规则等
```

端到端（需要管理员 PowerShell）：

```powershell
# 宿主内核：安装 → 启动 → 日志 → 崩溃自动重启 → 优雅停止 → 卸载
$h = ".\target\debug\wsm-host.exe"
$c = ".\target\debug\wsm-test-child.exe"
& $h cli install WsmTest2 $c --crash-after 4 --spam 400
& $h cli start WsmTest2; Start-Sleep 6; & $h cli status WsmTest2
& $h cli tail WsmTest2 stdout 10
& $h cli stop WsmTest2; & $h cli remove WsmTest2

# 交互测试（会短暂抢占前台窗口，使用合成鼠标/键盘输入）
powershell -File tools\ui_smoke.ps1
powershell -File tools\ui_install_test.ps1
```

`tools\test-child` 参数：`--crash-after <秒>`、`--exit-after <秒>`、`--code <n>`、`--ignore-ctrlc`、`--spam <毫秒>`、`--stderr`。

---

## 许可

### 程序源码

本项目源码采用 **MIT License** 发布，详见 [`LICENSE`](LICENSE)。

Copyright (c) 2026 azhangg

在 MIT 许可下，你可以自由使用、复制、修改、合并、发布、分发、再许可及销售本软件副本，但需在副本中保留版权声明与许可声明；软件按“现状”提供，不附带任何明示或暗示的担保。

### 字体

- `assets/fonts/Audiowide-Regular.ttf` — © Astigmatic，SIL OFL 1.1（`OFL-Audiowide.txt`）
- `assets/fonts/Rajdhani-*.ttf` — © Indian Type Foundry，SIL OFL 1.1（`OFL-Rajdhani.txt`）
- `assets/fonts/ShareTechMono-Regular.ttf` — © Carrois Type Design，SIL OFL 1.1（`OFL-ShareTechMono.txt`）
- `assets/fonts/Michroma-Regular.ttf` — © Vernon Adams，SIL OFL 1.1（`OFL-Michroma.txt`）
- 中文使用系统自带的微软雅黑（`C:\Windows\Fonts\msyh.ttc` / `msyhbd.ttc`），不随程序分发。
