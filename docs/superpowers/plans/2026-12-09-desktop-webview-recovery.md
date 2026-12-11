# 独立桌面版白屏恢复实施计划

> **执行者须知：** 审核通过后，使用 `superpowers:executing-plans` 逐项实施；只有用户明确选择委派时才使用 `superpowers:subagent-driven-development`。步骤用复选框跟踪。本文只是计划，不授权实施、提交、发布或进程故障注入。

**Goal / 目标：** Windows WebView2 故障后有界恢复界面，React 异常有可操作提示，同时保持后台网关、数据库和终端连续运行。

**Architecture / 架构：** 桌面宿主新增 `desktop_ui`，由纯 Rust 策略、原生窗口执行器、Windows COM 事件适配和脱敏日志组成。共享前端只增加通用错误边界，桌面就绪握手和诊断放在宿主适配层；不把 SaaS 或 Windows 依赖放回共享核心。

**Tech Stack / 技术栈：** Rust、现有 Tauri 2.11.5 / tauri-runtime-wry 2.11.4 / wry 0.55.1 / webview2-com 0.38.2，React、TypeScript、Vitest、Testing Library。

**Spec / 设计依据：** `docs/superpowers/specs/2026-12-09-desktop-webview-recovery-design.md`。

日期：设计及计划文件名沿用 2026-12-09；本次续接补写于 2026-12-10。状态：待用户复核，所有实施步骤尚未执行。

## 全局约束

- 在现有 `main` 上工作，不新建分支/worktree；保留 `.zcode/`，不读取、修改或暂存它。
- 起点为 `a94727a`；既有 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`src-tauri/tauri.conf.json` 的 0.24.0 改动不能回滚或作为本轮成果。实施若需增加依赖，只追加相应依赖项，保持既有版本值。
- 初始窗口 generation 为 0，重建递增；单次仅一个恢复动作。自动恢复滚动 120 秒内最多 3 次，延迟为 1、3、10 秒；每次执行到新文档就绪最多 20 秒。
- renderer exited 使用 reload；browser exited 使用 rebuild；reload 失败后的下一次升级 rebuild。GPU、utility、子 frame、未知辅助进程退出及 render unresponsive 只记录，不自动破坏界面状态。
- 不调用应用 relaunch/restart，不调用 core 启停、数据库关闭、终端重建或网关重启；不默认禁用 GPU，不删除 profile、缓存或用户数据，不增加遥测。
- 恢复不保证保留未保存表单和前端内存状态。真正退出优先，更新流程不能被自动恢复阻止。
- 日志为 `AppPaths::logs_dir/desktop-ui.log`，当前及 `.1` 共两份，每份最多 1 MiB，单条最多 2048 字节；禁止 URL、账号、token、异常 message/stack、请求数据、COM 错误原文和 document ID。
- 原生逻辑仅进入 `desktop` feature；Windows COM 类型仅在 Windows 模块出现。server-only 和非 Windows 构建不能依赖 Windows 专属实现。
- 只使用 dev 和 AI 两个构建通道。AI 验证设 `$env:CARGO_TARGET_DIR='target-codex'`；先按仓库规则查询分流器，不写死物理目录、不并行 Cargo、不建立第三套 target。
- 本轮不执行旧移植队列、OAuth 修改、凭据拦截处理、插件回写、缓存清理、提交、tag、推送或发布。每项完成仅记录验证检查点，提交须另获授权。

## 重点审查（每项均落实到测试）

1. reload 中 browser 崩溃、重复 COM 通知和迟到 timer/ready：只执行一次有效升级，旧动作不能完成新动作（任务 1、3、4）。
2. 最后一个窗口暂时销毁与真正退出竞争：仅恢复窗口缺席时阻止无 code 的隐式退出，明确退出必须成功；失败后托盘仍能操作（任务 4）。
3. 隐藏、最小化、最大化和恢复中点击托盘：不抢焦点，不写回最小化哨兵坐标，不丢 show-intent（任务 4、6）。
4. 首屏资源失败、root fallback、StrictMode、首次 ready 早于 setup：错误提示可重试，握手恰当去重且不会虚报恢复成功（任务 4、5）。
5. 日志磁盘不可写/事件风暴、共享页面 render 回调抛错、持久页面切换：恢复不被日志拖垮，侧边栏仍可导航，健康持久页面不重挂载（任务 2、5）。

## 文件职责与依赖顺序

| 文件 | 责任 |
| --- | --- |
| 新增 `src-tauri/src/desktop_ui/policy.rs`、`policy_tests.rs` | 可控时钟状态机和限流，不接触 Tauri/文件/业务服务 |
| 新增 `src-tauri/src/desktop_ui/diagnostics.rs`、`diagnostics_tests.rs` | 白名单事件、限量异步队列和轮转 |
| 新增 `src-tauri/src/desktop_ui/windows.rs`、`windows_tests.rs` | COM 注册/解绑、事件分类、当前文档校验；COM 对象只留在 UI 线程 |
| 新增 `src-tauri/src/desktop_ui/mod.rs`、`host.rs`、`host_tests.rs`、`commands.rs` | 协调策略与窗口动作、状态保存、命令校验和平台空实现 |
| 修改 `src-tauri/src/lib.rs`、`desktop.rs` | feature gate、setup/事件循环/托盘接入，现有后台生命周期保持不变 |
| 修改 `src-tauri/Cargo.toml`、必要时 `Cargo.lock` | 直接声明已经锁定的可选 Windows 依赖，不升级 Tauri 或改版本号 |
| 新增 `src/host/ApplicationRoot.tsx`、`src/host/desktopUi.ts` | 宿主 root 边界、桌面 ready 和枚举诊断 |
| 修改 `src/main.tsx`、`src/components/ui/ErrorBoundary.tsx`、`src/host/HostApp.tsx` | root 接线、安全 fallback、通过 callback 注入页面诊断 |
| 新增 `src/app/screens/ScreenBoundary.tsx`；修改 `ScreenOutlet.tsx`、`src/app/AppShell.tsx` | 在边界子组件内执行 render 回调，隔离普通/持久页面 |
| 新增 `tests/host/ApplicationRoot.test.tsx`、`tests/host/desktopUi.test.ts`、`tests/ErrorBoundary.test.tsx`、`tests/app/ScreenBoundary.test.tsx`；扩展 `tests/app/AppShell.test.tsx` | 前端行为和生命周期回归 |
| 新增 `src-tauri/src/desktop_ui/smoke.rs`（仅 debug）、`scripts/desktop-ui-recovery-smoke.ps1` 及其 Pester 测试 | 隔离开发实例、安全 PID 筛选及故障注入验收 |
| 新增 `docs/validation/2026-12-09-desktop-webview-recovery.md`（实施阶段） | RED/GREEN、自动化结果与真实验收证据；未执行项明确标记 |

顺序：1 → 2 → 3 → 4 → 5 → 6。不得把单元测试通过等同于真实 WebView2 故障恢复验收。

## Task 1：纯策略状态机

**文件：** 新增 `desktop_ui/policy.rs`、`policy_tests.rs`、模块入口；在 `src-tauri/src/lib.rs` 用 `#[cfg(feature = "desktop")] mod desktop_ui;` 接入。

**接口：** `RecoveryPolicy::new(generation: u32) -> Self`；`handle(&mut self, event: PolicyEvent, now: Duration) -> Vec<Effect>`。`now` 是宿主基于同一个 `Instant` 的单调经过时间，测试可直接推进，不使用系统 UTC 计算限流。

- `Action = Reload | Rebuild`；`Phase = Healthy | Scheduled | Recovering | Stopped | ShuttingDown`。
- `Fault = RendererExited | BrowserExited | RendererUnresponsive | AuxiliaryExited | Unknown`。
- `PolicyEvent` 包含带 generation 的 `Fault`、带 attempt ID 的 `Due/Failed/Deadline`、经任务 4 校验的 `Ready { generation, document_id, attempt }`、`ManualRecover/ShowRequested/Shutdown`。初始 ready 的 attempt 为 `None`。
- `Effect` 包含 `Schedule { attempt, delay }`、`Execute { attempt, action, generation, timeout }`、`Cancel { attempt }`、`Show`、`Recovered`、`Stopped`。attempt 使用 Rust 内部单调 `u64`，不暴露为前端输入。
- 记录当前 generation、递增 attempt、最近自动尝试时刻、当前/已退役 document ID、show-intent。document ID 只存在内存；退役记录有界，最终新旧文档判断还须任务 4 的原生当前文档校验，不能只依赖一个历史字符串。

- [ ] **1.1 先写失败测试。** `renderer_schedules_reload` 断言延迟 `Duration::from_secs(1)`、动作 `Reload`；`browser_promotes_inflight_reload` 断言旧 attempt 被取消、新动作 `Rebuild`、次数增加一次；重复 browser 通知不再增加次数。
- [ ] **1.2 补齐限流/时序失败测试。** `auto_budget_is_three_in_120_seconds` 断言 `assert_eq!(delays, [1, 3, 10])`，已安排次数 `assert_eq!(attempts, 3)`，第 4 次进入 `Stopped`；`deadline_is_twenty_seconds` 从 Execute 起计时，断言 19999 ms 未超时、20000 ms 超时；`manual_is_one_bounded_attempt` 断言手动失败不自动重排、不清空自动历史；`sleep_does_not_duplicate_due` 断言大步推进后最多执行当前有效 attempt。
- [ ] **1.3 补齐输入边界测试。** GPU/辅助退出、unresponsive、正常退出不产生 Execute；旧 generation/attempt/已退役 document 不能报告成功；`Shutdown` 后所有 timer/ready/故障均不得安排恢复。
- [ ] **1.4 运行 RED。** 在 `src-tauri` 下设置 AI 通道后运行 `cargo test --lib desktop_ui::policy`；先证明新增断言因缺少实现/行为失败，记录退出码，不把环境或链接错误当功能 RED。
- [ ] **1.5 实现最小策略。** 自动预算在安排一个新自动动作时登记，重复事件不登记；120 秒边界使用半开历史窗口，已满预算进入 Stopped 后不靠 timer 自行复活。升级算新动作；每次 Due 后才启动覆盖整个原生执行及 ready 等待的 20 秒期限。成功不清空滚动历史；手动一次优先 rebuild 并记录用户主动显示意图，正在执行时重复点击合并。
- [ ] **1.6 运行 GREEN。** 重跑任务 1 的全部测试，断言各分支及次数边界通过；更新检查点，不提交。

## Task 2：脱敏、限量本地诊断

**文件：** 新增 `desktop_ui/diagnostics.rs`、`diagnostics_tests.rs`。

**接口：** `UiDiagnostics::start(logs_dir: PathBuf, app_version: &str) -> Self`；`try_record(&self, record: UiRecord)` 为无阻塞、尽力而为。`UiRecord` 仅有 UTC 时间、受限应用/运行时版本、generation、固定事件/动作/阶段枚举及可选数值 kind/reason/exitCode/attempt 序号/结果。没有自由 message 字段；前端诊断仅接受 `RootRender | ScreenRender | WindowError | UnhandledRejection` 四种枚举。

- [ ] **2.1 先写失败测试。** `rotates_at_one_mib` 断言当前和 `.1` 均不超过 `1024 * 1024` 字节；`record_is_at_most_2048_bytes` 对 UTF-8 字节而非字符计数；`schema_excludes_sensitive_fields` 检查序列化键白名单，未知字段/枚举被拒绝，版本只允许数字、点、短横线且至多 64 字节，不能借版本字段带入 URL/token。
- [ ] **2.2 写容错失败测试。** 用临时目录模拟只读/路径为普通文件、队列满和连续 10000 个辅助通知，断言不 panic、不阻塞恢复、队列长度有界；不以真实 E 盘空间或用户目录做测试。
- [ ] **2.3 运行 RED。** `cargo test --lib desktop_ui::diagnostics`，记录真实失败断言。
- [ ] **2.4 实现写入器。** 有界队列容量 128，由单个后台 worker 处理 JSONL；相同辅助类型每 5 秒最多落一条固定摘要，不增加自由字段。轮转前计算新行字节长度，轮转仅操作当前日志和 `.1`，错误吞为固定结果枚举。COM 回调只入队，不能同步写磁盘或序列化异常对象。
- [ ] **2.5 运行 GREEN。** 重跑任务 2，验证 JSONL 可解析、两份大小和脱敏哨兵断言全部通过；worker 停止有界，恢复和真实退出不等待无限 flush；更新检查点，不提交。

## Task 3：Windows WebView2 事件绑定与线程边界

**文件：** 新增 `desktop_ui/windows.rs`、`windows_tests.rs`；修改 `desktop_ui/mod.rs`、`src-tauri/Cargo.toml` 和必要的 `Cargo.lock`。

**接口：** `NativeSnapshot { generation: u32, fault: Fault, kind: Option<i32>, reason: Option<i32>, exit_code: Option<i32> }`；`windows::attach(window: &tauri::WebviewWindow, generation: u32, sink: NativeEventSink) -> Result<(), UiStage>`；`detach(app: &tauri::AppHandle, generation: u32) -> Result<(), UiStage>`。`NativeEventSink = Arc<dyn Fn(NativeEvent) + Send + Sync>` 只传 owned 数据；`NativeEvent` 包括 `Process(NativeSnapshot)`、带 generation 的 `MonitorAttached/MonitorDetached/MonitorFailed`、带 generation/导航序号的 `NavigationStarted`，以及带 generation/导航序号/attempt/documentId 的 `DocumentVerified`。关键故障按 generation 合并并保留 browser 高于 renderer 的优先级，不能因日志队列满而丢失；辅助通知只走限量诊断。`UiStage` 为 `Bind | Reload | Destroy | WaitDestroyed | Build | Restore | Ready`，禁止携带底层错误原文。attach/detach 的返回值仅代表调度成功，UI 线程回传 `MonitorAttached/MonitorDetached/MonitorFailed` 才代表实际结果。

- [ ] **3.1 先写分类失败测试。** `maps_all_known_process_kinds` 用锁定 bindings 中的常量逐项覆盖顶层 renderer/browser、frame renderer、GPU、utility 等类型，未知数值只记 Unknown；`normal_browser_exit_does_not_recover` 断言正常退出无自动动作；`missing_extended_args_keeps_kind` 断言获取 reason/exitCode 失败仍保留基础 kind。
- [ ] **3.2 写绑定生命周期失败测试。** 在同文件私有事件注册适配器后使用假的 token 注册表：断言每个成功 add 恰有一次 remove；任何后续 add 失败会回收此前已注册的 token；连续三次 attach/detach 不累积 handler；解绑后的回调和重复 browser 通知不能触发旧 generation 恢复。此测试不能冒充真实 COM 线程验收。
- [ ] **3.3 运行 RED。** `cargo test --lib desktop_ui::windows`，记录缺失分类/注册释放导致的失败。
- [ ] **3.4 声明最小依赖。** 在 Windows target dependencies 中追加 optional `webview2-com = "=0.38.2"` 和与其匹配的 `windows = "0.61"`，由 `desktop` feature 启用；只使用所需 API feature。不得通过升级依赖或打开 server 默认 desktop 来消除类型冲突。
- [ ] **3.5 实现线程内注册。** `with_webview` 中读取 `controller().CoreWebView2()`，注册 `ProcessFailedEventHandler` 及用于标记当前文档的 `NavigationStarting`；environment 按能力 cast 到 `ICoreWebView2Environment5` 后注册 `BrowserProcessExitedEventHandler`。扩展 args 可用时才取数值 reason/exitCode，绝不读取进程描述/页面 URL 入日志。
- [ ] **3.6 实现释放和降级。** COM 接口、handler 和 `i64` event token 保存在 UI 线程拥有的注册表，不放进 Tauri managed state，不写不安全的 Send/Sync 实现；回调不持有自身 COM 接口，使用弱协调器/消息入口避免环。回调只归类和调度，不能同步 destroy/build。缺少 Environment5 时记录 Bind 能力降级，ProcessFailed 仍有效；关键注册失败不得假装监听成功。
- [ ] **3.7 运行 GREEN。** 重跑任务 3 并执行 `cargo check`、`cargo check --no-default-features --features standalone-server --bin ai-switch-server`；确认 server-only 不启用新增 optional Windows 依赖。记录非 Windows 原生适配为空实现，真正跨平台编译在任务 6 的既有环境/CI 验证，不用 Windows 单次 check 代替。

## Task 4：窗口执行器、退出竞态与原生 ready 命令

**文件：** 新增 `desktop_ui/host.rs`、`host_tests.rs`、`commands.rs`；修改 `desktop_ui/mod.rs`、`src-tauri/src/desktop.rs`。

**接口：** 应用持有 `Arc<UiCoordinator>`，内部策略短锁，COM 不入锁。

- `UiCoordinator::install(app: &tauri::AppHandle) -> Result<(), UiStage>` 接初始 main；`dispatch(event: PolicyEvent)` 处理策略；`begin_shutdown()` 使所有动作失效。
- `request_show()` 合并显示意图；`request_manual_recovery()` 发起一次有界尝试；`should_prevent_implicit_exit(code: Option<i32>) -> bool` 仅判定恢复引起的窗口缺席。
- 窗口执行器依赖私有 `UiWindowHost`，测试替身记录 `snapshot/detach/destroy/manager_absent/build/attach/restore/show` 调用序列；生产实现只持有 AppHandle 和窗口快照，不能持有 core owner 或重新创建 AppState。
- `desktop_frontend_ready(window: tauri::WebviewWindow, generation: u32, document_id: String, ui: tauri::State<'_, Arc<UiCoordinator>>) -> Result<(), String>` 为 async Tauri command，JS 参数为 `{ generation, documentId }`。
- `desktop_ui_diagnostic(window: tauri::WebviewWindow, generation: u32, kind: FrontendDiagnostic, ui: tauri::State<'_, Arc<UiCoordinator>>) -> Result<(), String>` 只接任务 2 的四个枚举。返回错误只用固定 code，不拼接输入。

- [ ] **4.1 先写执行顺序失败测试。** `rebuild_waits_for_destroyed_and_manager_removal` 断言 `snapshot < detach < destroy < Destroyed < manager_absent < build < attach < ready`；同 label 仍占用时不能 build，也不能更名规避。`native_return_is_not_frontend_ready` 断言 reload/build 返回 Ok 后仍在 Recovering，直到新文档 commit 握手。
- [ ] **4.2 写故障和窗口状态失败测试。** destroy/build/restore/attach 任一步失败、Destroyed 未到、manager 未移除、首屏一直无 ready 均受同一 20 秒期限约束。隐藏/最小化状态不 show/focus；保存普通尺寸/位置而非最小化哨兵值；最大化恢复；重建期间多次 ShowRequested 最终只聚焦一次，不能把 show-intent 丢在被取消的 attempt 中。
- [ ] **4.3 写退出和后台连续性失败测试。** `explicit_exit_wins_during_each_rebuild_stage` 对每阶段注入 tray quit、`ExitRequested(Some(0))` 和更新/重启的显式 code，断言无后续 build；`close_to_tray_is_not_failure` 不改变代际或预算；`no_window_stopped_keeps_tray_usable` 模拟 build 失败后托盘恢复/退出仍有效。假的业务生命周期计数保持 start=1、shutdown=0，旧数据库池可继续读写，终端实例不更换。
- [ ] **4.4 写握手失败测试。** 拒绝非 main、远程非授权页面、错误 generation、非 UUID/超过 64 字节 documentId、旧/重复 ready。模拟“旧页面迟到 ready，reload 已开始但同 generation”不能完成恢复；首次 ready 先于 install 只暂存一个受限候选，install 后校验；初始无 ready 只记诊断，不能形成自动恢复循环。
- [ ] **4.5 运行 RED。** `cargo test --lib desktop_ui::host`；上述测试必须在 host 接线前证明失败。
- [ ] **4.6 实现协调和重建。** 策略执行结果在释放锁后调度到事件循环；每个 timer 和异步完成都带 attempt/generation，再次校验后生效。按 4.1 顺序使用 `destroy()` 而不是 close；收到 Destroyed 后仍须确认 Tauri manager 的 main window 和 main webview 均已移除。按 label 查找现有 main 的 `WindowConfig`（不假定数组第 0 项），用其克隆和 `WebviewWindowBuilder::from_config` 创建相同 main，沿用 profile、权限、入口和 dragDrop 等配置；只覆盖必要的可见性、快照及 generation initialization script。
- [ ] **4.7 实现 browser 确认与总期限。** BrowserProcessExited 通知先缓存为只含数值的终止确认。解绑后不依赖已注销 handler 再通知：已确认直接继续；未确认时在 Destroyed/manager 释放后以旧 browser PID 的进程句柄作有界存活检查，避免 PID 复用；能力不可用时走设计中的有界销毁降级。不能每一阶段重新给 20 秒，任何等待到总期限都返回失败而非同步卡住 UI。需要额外 Win32 API feature 时只补任务 3 的 optional windows 依赖 feature。
- [ ] **4.8 实现命令校验与当前文档证明。** 除 main label 外校验入口属于应用本地/开发授权 origin，不能开放给任意 URL。initial generation 默认 0；重建初始化脚本写入 `window.__AI_SWITCH_UI_GENERATION__`。reload 保留窗口 generation，但记录原生导航序号与旧文档 ID；ready 候选通过当前 WebView 执行只读脚本核对 `window.__AI_SWITCH_UI_DOCUMENT_ID__` 后才能交策略，异步校验结果还须匹配原生导航序号和当前 attempt。不能只凭“不同字符串”接受旧文档迟到 IPC；document ID/脚本结果均不得落盘。
- [ ] **4.9 接入现有桌面生命周期。** 在自动窗口可能发送 ready 前 manage 协调器，setup 安装监听；命令加入现有 generate_handler，不加入 Web/server 命令路由。focus_main_window 转为协调器 show 请求。Windows 托盘新增 `tray-recover` /「恢复界面 / Recover interface」；quit 和真正 close 先 begin_shutdown 再走原有 app.exit。RunEvent 中只对恢复销毁导致的 `ExitRequested { code: None }` 调 prevent_exit；已有 `RunEvent::Exit` 后台清理逻辑保持原职责，不移进窗口 Destroyed。进入 stopped 后不主动退出应用，已经防止的销毁退出不能另行补发；不能全局吞掉所有无 code 退出。
- [ ] **4.10 实现原生停止提示。** 现有 dialog 插件显示「界面恢复失败，后台仍在运行，可从托盘重试 / Interface recovery failed. Background services are still running. Retry from the tray.」；每次 stopped 失败阶段至多一次，不能每个重复事件弹窗。手动尝试不清预算、不触发无限自动循环，正常关闭及更新时不弹出失败提示。
- [ ] **4.11 运行 GREEN。** 重跑 host、policy、Windows 绑定测试以及 `cargo test --lib core_runtime_host`、`cargo check`，确认后台生命周期回归通过，解锁后再清理原生对象，退出不死锁。更新检查点，不提交。

## Task 5：前端错误隔离与每文档一次的就绪握手

**文件：** 新增 `src/host/ApplicationRoot.tsx`、`src/host/desktopUi.ts`、`src/app/screens/ScreenBoundary.tsx`；修改 `src/main.tsx`、`src/components/ui/ErrorBoundary.tsx`、`src/app/screens/ScreenOutlet.tsx`、`src/app/AppShell.tsx`、`src/host/HostApp.tsx`。新增文件表中的四份前端测试，扩展 `tests/app/AppShell.test.tsx` 和现有 `tests/ApplicationEntry.test.tsx`。

**接口：**

- `ApplicationRoot({ children }: { children: ReactNode })` 包在 main.tsx 的 ApplicationEntry 外；其本身不导入 SaaS、query client、I18nProvider 或 motion。
- 通用 `ErrorBoundary` 增加可选 `variant: 'root' | 'screen'`、`resetKey: string | number`、`onError?: () => void`，保留现有 children/label 兼容入口；内部保存安全的失败标记，不对 unknown error 调用 String/读取任意属性。
- `ScreenBoundary({ render, resetKey, onError })` 中由边界下面的独立子组件执行 `render(): ReactNode`，而不是在父组件生成 JSX 前先求值。
- `AppShellProps` 和 ScreenOutlet 增加可选 `onScreenError?: () => void`，HostApp 注入固定分类回调；共享 app 层绝不反向导入 host/desktopUi。移除 HostApp 中已被统一隔离替代的 Vibe 专用重复边界，保留 after-first-visit 语义。
- `getDocumentIdentity(): { generation: number; documentId: string }` 在每份文档创建一次 UUID，并写到 `window.__AI_SWITCH_UI_DOCUMENT_ID__`，为任务 4 提供当前文档校验；generation 取初始化注入值，无注入为 0，拒绝非整数/越界值。
- `notifyReadyOnce(): Promise<void>` 和 `reportFrontendDiagnostic(kind: 'root-render' | 'screen-render' | 'window-error' | 'unhandled-rejection'): void` 使用现有桌面 transport 调用任务 4 命令；非 desktop 为 no-op。Promise 拒绝由适配器消费，不能制造新的 unhandledrejection 循环。

- [ ] **5.1 先写 root 失败测试。** `root_fallback_needs_no_provider` 在无任何业务 provider 时让子组件 throw，断言出现双语 role=alert 和重试按钮；点击后正常子组件重挂载，不调用 location.reload 或进程 restart。再让组件抛字符串及具有危险 toString 的对象，fallback 仍可用且不显示异常原文。
- [ ] **5.2 写页面失败测试。** render 回调自身和后代各抛一次，ScreenBoundary 都能捕获；正常/持久页面失败时导航仍可操作，切路由清除旧错误，未知 route 的 renderUnknown 回调也在边界子树中执行。对健康持久页面记录 effect 挂载次数，导航三次后仍等于 1；不能用随路由变化的 React key 强制重建健康持久页面来重置错误。
- [ ] **5.3 写 ready/监听失败测试。** StrictMode 下每份 documentId 只调用一次 ready，root fallback 首次 commit 也发送 ready；渲染前不发。重新渲染/根重试沿用同一文档 ID，真正新文档产生新 ID。卸载后 error/unhandledrejection 监听数量回到基线；二次挂载只有一组监听。普通 Web、SaaS portal 均不调用桌面命令；事件中放入 token/URL/stack 哨兵，transport 参数里只出现枚举和 generation。
- [ ] **5.4 运行 RED。** 从仓库根运行 `pnpm exec vitest run tests/host/ApplicationRoot.test.tsx tests/host/desktopUi.test.ts tests/ErrorBoundary.test.tsx tests/app/ScreenBoundary.test.tsx tests/app/AppShell.test.tsx tests/ApplicationEntry.test.tsx`，确认先因新增行为缺失而失败，记录断言。
- [ ] **5.5 实现通用边界。** root 文案固定为「界面发生异常 / Interface error」「后台服务不会因重试而重启。 / Retrying does not restart background services.」「重试界面 / Retry interface」，采用原生 HTML/基本样式，不依赖业务上下文。Retry 只 reset 边界；失败时调用无参数 onError，不能传错误对象给诊断，并移除边界自身对原始 message/stack 的主动 console 输出（React 开发告警不作为产品诊断采集）。页面边界的 resetKey 改变时只重置已失败状态，健康持久页面不重挂载；access/mount/visited 规则不改变。
- [ ] **5.6 实现宿主适配和接线。** ApplicationRoot 在正常或 fallback 的首次 React commit 后触发 notifyReadyOnce；去重状态按 document 而非组件实例保存，StrictMode effect 清理不清除已发送标记。安装/卸载两个全局诊断监听必须对称，不 preventDefault，不由每次拒绝触发 reload，不设置可误判睡眠/隐藏的 JS 心跳。HostApp 的 onScreenError 只上报 screen-render 枚举，不上传 route/label/错误值。
- [ ] **5.7 运行 GREEN。** 重跑 5.4，并运行 `pnpm typecheck`、`pnpm test:run`、`pnpm build`。确认 ApplicationEntry 的 desktop/admin/portal 分流、共享边界契约和 Vibe 生命周期测试全部通过；更新检查点，不提交。

## Task 6：隔离开发验收、全量回归与证据收口

**文件：** 新增仅 `#[cfg(all(windows, debug_assertions))]` 编译的 `desktop_ui/smoke.rs`、`scripts/desktop-ui-recovery-smoke.ps1`、`scripts/desktop-ui-recovery-smoke.Tests.ps1`；仅为调试接线修改 `desktop.rs`，不修改生产 AppPaths 解析约定。新增 `docs/validation/2026-12-09-desktop-webview-recovery.md`。

**接口与隔离约定：** `SmokeSession::from_env() -> Result<Option<Self>, SmokeError>` 只在明确设置 `AI_SWITCH_UI_RECOVERY_TEST_DIR` 时启用，值必须是仓库 `.codex-run/desktop-ui-recovery/<UUID>` 下已建哨兵的绝对路径；release 不编译此测试入口；生产路径及配置均不因这些环境变量改变。使用 `AppPaths::from_data_dir` 分配全新 data 子目录，使用现有 Context::config_mut 给该实例设置唯一标识、窗口标题与单独 WebView data_directory；生产 tauri.conf.json 不改。只读/写此目录下的 request.json、response.json 作为带会话 nonce 的 debug 本地控制通道，不新增 release IPC 或 HTTP 端点。

- [ ] **6.1 先写验收工具安全失败测试。** PowerShell 测试只用假进程表和 mock：无明确进程、同名其他 profile、错误父链、创建时间改变/PID 复用、缺少命令行权限、路径越出会话目录、哨兵不匹配均拒绝 Stop-Process。Rust 测试覆盖：测试路径未设置不改变默认行为，非法目录 fail closed，release 无调试命令；debug 模式不能使用安装版路径/profile/默认服务端口。
- [ ] **6.2 运行 RED 并实现最小验收支架。** 先执行 `Invoke-Pester -Script ./scripts/desktop-ui-recovery-smoke.Tests.ps1 -PassThru`，失败数非零即失败；测试兼容本机已有 Pester，不为此新增第三套构建环境。实现 `-PrepareOnly` 创建唯一会话/哨兵和无用户账号的初始设置；`-RunDirectory <path> -Scenario <name>` 只操作该会话。测试支架用新的空闲 loopback 端口，绑定竞态失败就停止，绝不退回安装版端口。跳过该 debug 会话的自动启动/协议注册、更新安装和外部账号发现等会影响真实系统的集成，不复制真实 settings/数据库来省步骤。
- [ ] **6.3 验证隔离后再启动。** 从分流器确认 AI 通道；启动该会话的开发实例时仍使用 `CARGO_TARGET_DIR=target-codex`，不新建 target。启动前后输出已解析的数据目录、WebView profile、端口、主进程 PID/创建时间至临时验收报告；逐一确认都不属于安装版。Start-Process 如用于后台 helper 必须 `-WindowStyle Hidden`。不能确认时立即停止验收，不重启/终止安装版来补证。
- [ ] **6.4 建立后台连续性基线。** 在独立实例里启动一个无外网请求的本地 listener 和一个持续递增计数的测试终端；保留数据库连接/事务探针。记录主 PID、core owner 身份、listener 地址/启动次数、数据库池未关闭与事务读写结果、终端 session/子进程 PID/计数。恢复模块不调用业务 lifecycle 是代码审查项，探针存活是动态证据，两者都要有。
- [ ] **6.5 分别注入并验收。** 只有确认会话隔离和精确进程归属后，才按下表执行；process 选择须同时校验 PID、创建时间、父子链及 profile，执行前再核对一次。禁止 `taskkill /IM` 或按 msedgewebview2.exe 名称批量结束。

| Scenario | 注入与预期 |
| --- | --- |
| renderer | 只结束独立实例顶层 renderer；记录原生事件、一次 reload、新文档 ready；窗口 generation 不伪增 |
| browser | 只结束其 browser PID；按 Destroyed/manager 释放顺序 rebuild 为相同 main，新 generation ready，profile 不清空 |
| budget | 用仅 debug 的阻止 ready/构建失败控制制造连续失败；确认 1/3/10 秒、3/120 秒、20 秒期限及 stopped；托盘一次手动恢复只有一次尝试 |
| auxiliary | 通过 debug 事件入口模拟 GPU/utility/子 frame/未知及 unresponsive，确认只记诊断；此项不冒充真实 GPU 崩溃验收 |
| visibility | 隐藏、最小化、最大化各触发 browser 故障，状态按设计恢复；自动恢复不抢焦点 |
| show-race | 销毁到创建之间点击托盘显示，多次点击合并，新窗口可用后显示聚焦 |
| exit-race | 在等待、destroy、build、ready 各阶段请求退出；无后续重建，原有后台清理恰执行一次；正常关闭到托盘不误恢复 |
| root/page | 用 debug 测试组件触发 root 与 screen render 异常，分别可重试/可导航；根 fallback 仍握手，后台不重启 |

- [ ] **6.6 每项核对证据。** 除真正退出场景外，6.4 的主 PID、core owner、listener 实例、数据库池和终端 session/PID 均不变化，终端计数跨故障持续递增；恢复前后数据库事务可用。核对 desktop-ui.log 的事件、时限、两份文件上限和脱敏。任何不符都记失败，不凭“现在有画面”宣告完成；同 PID 不足以证明所有服务未重启。
- [ ] **6.7 运行全量回归。** 串行执行下一节命令，逐一记录退出码、测试数量和环境；对新改 Rust 文件定向格式检查，不能用全仓格式化覆盖无关文件。使用现有非 Windows 环境/CI 检查 cfg 与 server-only；没有环境就明确标未验证，不安装新 target 或推送来触发额外任务。
- [ ] **6.8 清理临时验收产物。** 先通过 debug 控制通道正常退出独立实例，确认对应 helper/终端子进程结束；只清理本次带哨兵的会话目录。Remove-Item 前 Resolve-Path 并验证绝对路径确在该会话目录内，使用 PowerShell LiteralPath 原生操作，不跨 shell 传递删除路径；不删除 dev/AI 构建缓存、安装版 profile 或用户数据。
- [ ] **6.9 保存真实结果并结束本任务。** validation 文档区分已执行/未执行、单元模拟/真实注入及尚未知的浏览器崩溃诱因；保留可复核的脱敏证据再删除临时原始文件。全部通过才标记修复完成，否则列出明确缺口。不自动提交、推送、发布或开始插件同步。

## 实施阶段验证命令（本次写计划不执行）

先在仓库根按 AGENTS.md 查询分流器；不存在分流器时使用规定的仓库内两通道回退，不盲目执行不支持的参数：

```powershell
cargo --target-router-info build --manifest-path src-tauri/Cargo.toml
$env:CARGO_TARGET_DIR = 'target-codex'
```

每个 Rust RED/GREEN 在 src-tauri 下使用上文 cargo 命令；最终从根目录串行执行：

```powershell
pnpm typecheck
pnpm test:run
pnpm build
pnpm release:manifest:test
pnpm rust:check
pnpm rust:test
pnpm server:check
# 每个命令都单独检查 $LASTEXITCODE；前项失败不能被后项成功吞掉。
```

PowerShell 安全测试用 `Invoke-Pester ... -PassThru` 的 FailedCount 判断，不以 $LASTEXITCODE 代替。Rust 定向格式检查使用现有 rustfmt 并指定实际修改文件；最终 `git diff --check` 退出 0。新 untracked 文档另行检查行尾空白，因为普通 git diff 不覆盖它们。

## 完成定义与自检映射

| 设计要求 | 计划覆盖 | 完成证据 |
| --- | --- | --- |
| renderer/browser 分级、去重/升级、有限重试、睡眠时序 | 任务 1、3、4 | 可控时钟和假 host 测试；renderer/browser 独立实例注入 |
| 同 main 重建、权限/profile 保持、COM 线程/释放 | 任务 3、4 | token 生命周期、执行序列及真实 browser 恢复 |
| generation/新文档握手、setup 竞态、资源失败 | 任务 1、4、5 | 迟到/重复 ready、原生当前文档证明、StrictMode 和超时测试 |
| 后台不重启、正常退出/更新优先、隐藏和托盘 | 任务 4、6 | 假 lifecycle 计数、退出竞态及 PID/listener/事务/终端连续证据 |
| root/page 错误隔离、持久页面、Web/SaaS 边界 | 任务 5 | 无 provider fallback、页面 render 抛错、导航/挂载次数、无桌面 IPC |
| 本地诊断大小/脱敏/不可写、原生提示和手动尝试 | 任务 1、2、4 | 白名单与轮转测试、风暴/不可写测试、stopped 手动验收 |
| feature/cfg、构建通道、开发实例隔离 | 任务 3、6 | Windows/server-only/已有非 Windows 检查、安全脚本和隔离证据 |

- [x] 已逐节对照设计的目标、非目标、故障分类、恢复顺序、握手、前端与诊断要求，映射到上述任务。
- [x] 接口一致：generation 为 u32、documentId 为 UUID；attempt 和原生导航序号仅在 Rust 内部；所有迟到完成以 generation/attempt/导航序号门控。
- [x] 五项重点审查均有明确测试归属；正常退出、隐藏窗口、辅助进程和日志故障不触发错误的自动重建。
- [x] Windows 逻辑不进入共享 app；HostApp 通过可选 callback 接诊断，无 SaaS 反向依赖。
- [x] 计划给出文件、签名、RED/GREEN、完整验证和安全验收，而非仅描述大方向；没有用整应用重启代替恢复。
- [ ] 用户复核设计文档及本计划，选择本会话执行或明确委派后，再开始任务 1。当前未实施任何产品代码，所有产品验收均尚未执行。
