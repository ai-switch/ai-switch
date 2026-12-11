# 桌面白屏恢复 — 实施验证记录

日期：2026-12-10。范围：独立桌面版白屏恢复（设计/计划见 `docs/superpowers/{specs,plans}/2026-12-09-desktop-webview-recovery*`）。所有改动保留在未提交工作区；未提交、未打 tag、未推送、未发布。

## 证据分级

本文明确区分三类证据：**单元/模拟**（进程内可控测试）、**本地自动化回归**（构建与全量测试）、**真实故障注入验收**（隔离开发实例 + 精确 PID 结束 WebView2）。第三类**未执行**，原因见文末。

## 任务 1-5：单元/模拟证据（已执行）

| 任务 | 验证 | 结果 |
| --- | --- | --- |
| 1 纯策略状态机 | `cargo test --lib desktop_ui::policy` | 全通过（限流 1/3/10 秒、120 秒 3 次、20 秒期限、迟到/退役文档、shutting-down 门控） |
| 2 脱敏诊断 | `cargo test --lib desktop_ui::diagnostics` | 5/5（1 MiB 轮转、2048 字节上限、schema 白名单、队列有界、磁盘失败降级） |
| 3 Windows COM 绑定 | `cargo test --lib desktop_ui::windows` | 9+2/11（分类、去重/升级、token 回收、导航序号、当前文档核验） |
| 4 窗口执行器/协调器 | `cargo test --lib desktop_ui::host` | 25/25（有界重建顺序、单期限、失败即停、退出竞态、browser 确认缓存、pending ready 回灌、origin 白名单） |
| 5 前端隔离/握手 | `vitest run` 指定文件 | 33/33（root fallback 无 provider、screen 边界 render 求值、StrictMode 一次 ready、诊断枚举脱敏、持久页不重挂载） |

Task 4 实现要点：生产 `TauriWindowHost` 走单一期限的 `run_rebuild`（按 label 克隆 `WindowConfig` 重建同名 `main`，带 generation 初始化脚本，恢复尺寸/位置/最大化，隐藏/最小化不抢焦点）；原生文档核验用 WebView2 `ExecuteScript` 返回布尔值，document ID 不落盘；`ExitRequested { code: None }` 仅在恢复窗口缺席时阻止；托盘新增“恢复界面”，退出/真实关闭先 `begin_shutdown`。

Task 5 实现要点：`ApplicationRoot` 为无业务 provider 依赖的根边界，首次 commit 后发 ready（fallback 同样发），全局 error/unhandledrejection 对称卸载且只传固定枚举；`desktopUi.ts` 每文档一个 UUID 并写入 `window.__AI_SWITCH_UI_DOCUMENT_ID__`，generation 取注入值否则 0；诊断枚举由 JS 连字符映射为 Rust `snake_case`。

## 任务 6：安全支架与本地回归（已执行）

- Rust 隔离会话支架 `desktop_ui/smoke.rs`（仅 `windows + debug_assertions + desktop` 编译）：`SmokeSession::from_env()` fail-closed —— 仅在 `AI_SWITCH_UI_RECOVERY_TEST_DIR` 指向仓库 `.codex-run/desktop-ui-recovery/<UUID>/` 且含哨兵时启用；相对路径、越界路径、非 UUID 目录、嵌套路径、缺哨兵全部拒绝。`cargo test --lib desktop_ui::smoke` 7/7。
- PowerShell 支架 `scripts/desktop-ui-recovery-smoke.ps1`：`Select-RecoveryWebViewProcess` 仅按精确 PID + 创建时间窗 + 父链 + profile 片段匹配，歧义即拒；不按进程名批量 kill。`Invoke-Pester -Script scripts/desktop-ui-recovery-smoke.Tests.ps1 -PassThru` 7/7（假进程表，无真实进程被启动/终止）。`-PrepareOnly` 创建带哨兵的隔离会话；`-RunDirectory -Scenario` 自动注入被明确禁用（需人工确认隔离实例后按计划手动执行）。
- 测试产生的 4 个带哨兵会话目录已按 6.8 校验绝对路径后清理，未触碰 dev/AI 构建缓存、安装版 profile 或用户数据。

## 全量回归（已执行，AI 通道 `CARGO_TARGET_DIR=target-codex`）

| 命令 | 结果 |
| --- | --- |
| `pnpm typecheck` | 通过 |
| `pnpm test:run` | 149 文件 / 1520 测试通过 |
| `pnpm build` | 成功（ocrad.js 的 fs/path 外置与 eval 警告为既有第三方依赖问题） |
| `pnpm release:manifest:test` | 退出 0 |
| `cargo test --lib`（Rust 全量） | 2736 通过 / 20 ignored / 0 失败 |
| `cargo check --lib` | 退出 0（既有 crate 警告） |
| `cargo check --no-default-features --features standalone-server --bin ai-switch-server` | 退出 0 |

## 未执行：真实 WebView2 故障注入验收（6.3-6.6）

计划中的 8 类真实场景（renderer/browser 退出、budget、auxiliary、visibility、show-race、exit-race、root/page）**未执行**。原因：这些场景要求先启动一个隔离的开发实例，并在终止进程前逐一确认其数据目录、WebView profile、监听端口和主进程 PID/创建时间**都不属于安装版**；进程选择必须同时校验 PID、创建时间、父子链与 profile，执行前再核对一次。

**2026-12-11 实测 fail-closed 证据**（只读枚举进程，未启动/终止任何进程）：
- 本机唯一的 `ai-switch.exe` 为 PID 20708，路径 `C:\Users\Admin\AppData\Local\AI Switch\ai-switch.exe`，父进程 `explorer.exe`，创建于 2026-12-08 21:22:35 —— 这是**安装版（installed release）**，不是隔离开发实例。
- 其 WebView2 browser 为 PID 13580（同上创建时间），profile 指向 `io.xyito.ai-switch`；下挂 crashpad/gpu/utility/renderer 子进程。
- 本机其他 WebView2 进程属于 GameViewer、OTools（net.lingyun.otools）、yoyocode（net.lingyun.yoyocode）等**无关应用**，profile 各异。

因此：**没有任何已确认隔离的 ai-switch 开发实例可供注入**，而唯一存在的 ai-switch 正是设计明令不得触碰的安装版。按设计 6.3“若开发实例隔离不能确认，停止进程注入，报告未验收，不碰安装版补证”，本轮 fail-closed，未对任何进程执行 Stop-Process/taskkill，也未启动新实例补证。这是客观不可执行，而非选择跳过。

安全支架（`SmokeSession::from_env` 与 `Select-RecoveryWebViewProcess`）已就绪并通过 fail-closed 测试；待用户在隔离环境显式提供并确认一个非安装版开发实例后，可按计划逐场景手工验收。

## 已知边界（非失败，未伪装完成）

- 4.7 的 browser PID 句柄快速存活检查**已实现**：`BrowserProcessExited` 回调捕获 `{pid, creation ticks}` 纯数值确认；`browser_exit_verdict` 纯函数处理“句柄打不开→已退出、PID/创建时间不符→复用即视为已退出、匹配→仍存活”，4 项单测通过；Windows `OpenProcess`+`GetProcessTimes` 只读实现，接入 `UiWindowHost::browser_gone()`，`run_rebuild` 仅在确认旧 browser 已消失时跳过 Destroyed 等待（解绑后 handler 无法通知的场景）；否则走有界销毁降级。能力不可用（未捕获 PID）时 verdict=Unavailable，保持原等待。该能力的真实触发仍需注入验证（见上节）。
- 前端握手与恢复闭环的端到端行为依赖真实 WebView2 故障注入，当前仅有单元/模拟证据。
- **真实诱因判定未完成**：设计明确禁止采集页面 URL、异常 message/stack、账号和请求内容，本地诊断只保留固定枚举与数值元数据；要判定 WebView2 崩溃的真实诱因必须有真实崩溃样本/转储，而本轮唯一运行的是安装版（不可触碰），无法安全取得样本。此前 0.22.0 的 Crashpad 元数据仅显示 2026-12-02 一次 browser 崩溃，证据不足以认定内存泄漏/GPU/磁盘等具体诱因。恢复机制不等于修复 WebView2 自身缺陷，不宣称已定位诱因。
