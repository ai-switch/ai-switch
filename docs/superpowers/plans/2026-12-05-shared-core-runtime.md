# Rust 公共初始化与生命周期实施计划（B）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. 不并行执行 Cargo。

**Goal:** 三种宿主入口复用公共配置/事件绑定和后台任务所有权，同时保证失败回滚、日志排空和插件安全卸载。

**Architecture:** 镜像 `services/core_runtime` 的小型 helper 与 guard；宿主保留 AppState、runtime、DB、listener 和退出编排。通过窄函数端口及有名字的 future 保留 privacy/proxy/video 等现存差异，不复制 SaaS/SDK 实现。

**Tech Stack:** 当前 Rust、Tokio、SQLx、现有 EventEmitter 与服务类型；测试使用现有 tempfile、Python 标准库/ctypes，不新增运行时依赖。

**Spec:** [设计第 6 节、R1–R5](../specs/2026-12-05-shared-core-host-boundaries-design.md)；[总计划](2026-12-05-shared-core-host-boundaries.md)。

## Global Constraints

- 不抽取依赖整个 AppState 的“大一统启动器”；共享模块不 import SaaS、Tauri、SDK、终端和 listener。
- 视图关闭只清理 React/transport，不停止 native 常驻服务。
- 插件代理只改 plugin-local 内存；不能修改宿主 HTTP_PROXY 等环境。
- DLL 卸载前等待线程、blocking work 和 active command barrier；不能超时丢句柄后报告成功。
- S 用 CARGO_TARGET_DIR=target-codex 且先查分流器；P 使用原有 native/target，不继承该设置；禁止第三套 target。
- 本计划不回移 PII 推理/计费算法，不整文件覆盖巨型 route_proxy_service，不提交/推送。

## Review Focus

1. Tauri setup 不在 Tokio context，直接 tokio::spawn 导致崩溃：B1/B3 显式 runtime Handle。
2. 已启动部分任务后 listener/config 失败，错误返回留下后台任务：B3 故障注入验证回滚。
3. shutdown future 中断后 JoinHandle 丢失、第二次 shutdown 假成功：B1 取消安全测试。
4. 日志 writer 被当普通任务 abort 导致末尾日志丢失：B1/B4 使用真实日志文件验证排空。
5. PII watchdog 原本 detached/只有 AbortHandle，或 blocking work 尚未退出：B3/B4 分宿主记录/等待。

## 文件分工与调用现状

以下 `<R>` 在 S 为 `src-tauri/src`，P 为 `native/src`；不是字面目录名。

两端新建 `<R>/services/core_runtime/{mod.rs,lifecycle.rs,prepare.rs,events.rs,tasks.rs,tests.rs}`，修改 `<R>/services/mod.rs`。两端另建 `<R>/core_runtime_host.rs` 作为允许不同的宿主 adapter，并在各自 `<R>/lib.rs` 声明。S 修改 desktop.rs、server.rs、services/pii_model/runtime.rs；P 修改 runtime.rs，并新建 runtime_tests.rs。不把 core_runtime_host 纳入 shared。

规划时观察到的差异必须保留：

| 项目 | S desktop | S server | P native |
| --- | --- | --- | --- |
| settings 读取失败 | 继续使用既有默认路径 | 启动返回错误 | 启动返回错误 |
| 进程 proxy startup | 当前有 | 当前入口未调用 | plugin-local apply_startup |
| privacy 初始化 | set_privacy_settings | set_privacy_settings | set_privacy_masking + PII set_enabled |
| emitter activity/live-log | 是 | 是 | 是 |
| active-attempt emitter | 是 | 当前入口未绑定 | 是 |
| pii_download.configure | 当前入口未调用 | 当前入口未调用 | 是 |
| recovery/video/backfill | 是 | 是 | 是 |
| preview compaction | 当前入口未启动 | 当前入口未启动 | 是 |
| PII watchdog | manager 内按需启动 | manager 内按需启动 | runtime 启动独立 loop |

“当前未调用”不等于应该补齐。本次只提取边界；不能借统一 bootstrap 给 server 新增代理环境行为、给两端补启动任务或覆盖 PII 实现。若实施时代码已变，更新证据及 adapter 参数后再改，不猜测。

## Task B1: 可重入、取消安全的任务 guard

**Files:** 两端 core_runtime/mod.rs、lifecycle.rs、tests.rs 与 services/mod.rs。

**Interfaces:**

```rust
pub type CoreFuture = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'static>>;
pub struct NamedTask { pub name: &'static str, pub future: CoreFuture }
pub struct CoreStartPlan {
    pub producers: Vec<NamedTask>,
    pub writer: Option<NamedTask>,
    pub close_log_input: Option<Box<dyn FnOnce() + Send + 'static>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorePhase { New, Starting, Running, Stopping, ProducersStopped, Closed }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleError { pub phase: &'static str, pub task: Option<String>, pub message: String }
pub struct CoreRuntime { /* 只拥有本次任务、writer 与关闭回调 */ }
impl CoreRuntime {
    pub fn new() -> Self;
    pub fn phase(&self) -> CorePhase;
    pub fn start(&mut self, plan: CoreStartPlan, handle: &tokio::runtime::Handle) -> Result<(), LifecycleError>;
    pub fn begin_shutdown(&mut self);
    pub async fn join_producers(&mut self) -> Result<(), LifecycleError>;
    pub async fn drain_writer(&mut self) -> Result<(), LifecycleError>;
    pub async fn shutdown(&mut self) -> Result<(), LifecycleError>;
}
```

start 在 spawn 前验证所有名字唯一及 writer/close_log_input 配对；若 start 前校验失败，释放 plan 拥有的输入回调（若有）且 phase 保持 New，不能 spawn；先登记/启动 writer，再 producers（不保证 Tokio 首次 poll 的调度顺序；日志输入通道须已就绪）。只允许 New 经 Starting 到 Running；Closed 不复用。begin_shutdown 只 abort producers，正常 abort 的 JoinError::is_cancelled 不当失败；panic/其他 join 错误需要报告但仍等完其他任务。join_producers 自动先 begin_shutdown；shutdown 即使 join 报错仍继续 drain_writer，再把错误按 task name 排序合并入 LifecycleError.message 并缓存结果，不能用早返回跳过排空；New 上 shutdown 直接到 Closed。drain_writer 在 ProducersStopped 后关闭输入并 join writer，绝不 abort writer 代替排空。

- [ ] **RED：** `core_runtime::tests` 添加 duplicate_names_spawn_nothing、producer_can_log_before_writer_first_poll、shutdown_drains_after_all_producers、shutdown_resumes_after_caller_cancellation、panic_still_joins_other_tasks、repeated_start_rejected、repeated_shutdown_same_result。核心断言：
  ```rust
  guard.shutdown().await.unwrap();
  assert_eq!(guard.phase(), CorePhase::Closed);
  assert_eq!(*events.lock().unwrap(), vec!["producer-drop", "log-input-close", "writer-drained"]);
  assert_eq!(guard.shutdown().await, Ok(()));
  ```
  测试用 oneshot/barrier 控制顺序；取消测试 drop 第一次 join future 后继续 shutdown，未完成句柄必须仍由 guard 持有。
- [ ] **运行 RED：** 依总计划环境，两端分别 `cargo test --manifest-path <Cargo.toml> --lib core_runtime::tests`，预期缺少实现/断言失败，不能 0 tests。
- [ ] **实现：** `&mut JoinHandle` 等待完成后再移除，避免先 take 再 await 导致取消丢失所有权；保存错误结果以支持再次关闭。Drop 仅 abort 后备并暴露未显式关闭诊断，不能宣称完成异步等待。
- [ ] **GREEN/checkpoint：** 上述用例全部通过；证明 guard 不持有/关闭 DB、runtime 或 listener；两端新模块一致，不提交。

## Task B2: 公共 prepare、事件绑定与任务工厂

**Files:** 两端 core_runtime/prepare.rs、events.rs、tasks.rs、tests.rs；core_runtime_host.rs 和 lib.rs（adapter 各自不同）。

**Interfaces:**

```rust
// 具体 AppPaths/AppSettings/RouteProxyRuntimeState/EventEmitter 类型复用各仓对应模块。
pub struct CorePreparePorts {
    pub apply_proxy: fn(&AppSettings),
    pub apply_privacy: fn(&RouteProxyRuntimeState, &AppSettings),
}
pub fn prepare_core(paths: &AppPaths, settings: Option<&AppSettings>, route: &RouteProxyRuntimeState, ports: CorePreparePorts);
pub struct EventBindings {
    pub active_attempts: bool,
    pub configure_download: Option<fn(&AppPaths, EventEmitter)>,
}
pub fn bind_core_events(paths: &AppPaths, route: &RouteProxyRuntimeState, emitter: EventEmitter, bindings: EventBindings);
pub fn common_producers(pool: sqlx::SqlitePool, route: &RouteProxyRuntimeState) -> Vec<NamedTask>;
pub fn live_log_writer(route: &RouteProxyRuntimeState, logs_dir: std::path::PathBuf)
    -> (Option<NamedTask>, Option<Box<dyn FnOnce() + Send + 'static>>);
```

prepare_core：有 settings 时先 apply_proxy，再 configure PII paths、request body limit、apply_privacy；None 时只做原有路径配置，不伪造默认设置。common_producers 仅创建 recovery、response-id backfill 两个未 spawn 的 future；video/compaction/watchdog 由 host 按上表加入 NamedTask。live_log_writer 必须连同 stop_persisting 回调成对返回；已有 writer 时不启动第二份。若 guard.start 拒绝 plan，必须调用该 plan 已取得的 close_log_input 释放持久化 sender，不能让失败初始化占住日志通道。

core_runtime_host 定义 `prepare_ports(profile: HostProfile) -> CorePreparePorts`、`event_bindings(profile: HostProfile) -> EventBindings`；S 的 HostProfile 为 Desktop/Server，P 为 Plugin，类型在 adapter 内，不流入公共模块。S server 的 apply_proxy 为显式 no-op 并说明现状，不套用 desktop 行为。P privacy callback 保留自身 set_privacy_masking 与 PII enable 顺序。共同类型仍从各仓已有 paths/models/services/web::event_bridge 导入。configure_download 的 S 值为 None；P 为调用其 pii_download().configure 的函数指针。S 没有同名下载配置 API，公共模块不能直接引用它再靠运行时 bool 禁用，否则编译仍失败。

- [ ] **RED：** 用端口 spy 验证顺序/None 分支；fake emitter 与配置函数 spy 验证 activity/live-log 始终绑定、两个可选绑定按表；common_producers 名称恰为 recovery、response-id-backfill，未调用 guard.start 前没有后台活动。断言：
  ```rust
  assert_eq!(producer_names, vec!["recovery", "response-id-backfill"]);
  assert_eq!(events, vec!["proxy", "privacy"]);
  assert!(!server_bindings.active_attempts);
  assert!(server_bindings.configure_download.is_none());
  ```
  adapter 测试独立进程环境快照：P apply/clear 前后的 HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY（含现存大小写）完全相同；S desktop 保留原服务测试语义。
- [ ] **运行 RED：** 两端 `--lib core_runtime` 和 `--lib core_runtime_host` 过滤器。
- [ ] **实现：** 抽取上述小 helper；不接 AppState，不在此创建 DB 或设置宿主进程环境；model prices override、HTTPS auto-start 留在 P adapter。
- [ ] **GREEN/checkpoint：** 两端指定测试与 cargo check 通过；公共文件相同、adapter 差异有解释。不新增账户/模型功能，不提交。

## Task B3: 接入三条入口、错误回滚及 PII 等待

**Files:** S desktop.rs、server.rs、core_runtime_host.rs、services/pii_model/runtime.rs；P runtime.rs、runtime_tests.rs、core_runtime_host.rs；两端 core_runtime/tests.rs。AppState 不新增 SaaS/SDK 相关公共字段；独立宿主用自己的 runtime owner 保存 guard。

**Interfaces:** 宿主使用 `Arc<tokio::sync::Mutex<CoreRuntime>>` 保存生命周期状态，重复退出请求经同一锁串行等待；公开业务 API 不变。S 新增 `PiiModelManager::shutdown_and_wait(&self) -> Result<(), String>`，保留原同步 shutdown 用于原调用者；这是宿主任务所有权调整，PII 模块仍标 pending，不同步算法实现。

- [ ] **RED：** 给入口增加针对生命周期的可注入内部函数/测试夹具（仅 crate 内或 cfg(test)，不加公开 ABI 命令），模拟 settings/config/绑定 listener/ready 前失败，断言启动过的每个 task Drop 都发生于 pool close 之前。
- [ ] **RED 特殊路径：** Tauri 从非 Tokio 线程调用 setup helper；在其 `tauri::async_runtime::block_on(async {...})` 内取得 Tokio Handle 后启动，测试无 context panic。P 任务列表必须含其独立 idle-watchdog；S 测 manager shutdown_and_wait 等待按需 watchdog 结束，禁用/重启 watchdog 不丢待 join 句柄。
- [ ] **实现 S：** desktop setup 与 server run_from_env 只使用一个 owner；prepare→emitter→writer/tasks→宿主 listener。S 维持共享 listener 的串行启动；RunEvent::Exit、server HTTP/HTTPS 返回和启动错误均显式走关闭编排，不能早 return 绕过 guard。S 原来只有 AbortHandle 的 watchdog 保存可 join 句柄/退役句柄并由 shutdown_and_wait 排空；不改推理、阈值或 cooldown。
- [ ] **实现 P：** new 中在创建任务之前就持有 guard；失败时 await rollback，再返回错误。旧 tasks/log_writer 字段被 guard 接替，commands、active barrier、runtime 所有权留在 PluginRuntime。顺序仍为停止接单/abort+join commands、force_stop/OAuth/PII、结束 producers、drain writer、close pool、drop state/runtime、等待 active、清 plugin-local proxy。
- [ ] **取消安全：** owner 锁被取消后 guard 仍在 owner 中，重新关闭继续等待。S PII 同步 shutdown 只能标记/取消并保留 pending join 记录，不能 take 后遗失；await 时不持 std::sync::MutexGuard。P 若某线程尚未结束则不能进入可卸载状态，不添加超时成功捷径。
- [ ] **GREEN/checkpoint：** B1/B2 用例 + S PII 非模型依赖的生命周期用例 + P runtime_tests 通过；S `pnpm rust:check`、`pnpm server:check`，P cargo check 通过；记录每个入口资源所有权和错误出口覆盖，不提交。

## Task B4: 真实宿主关闭/卸载与阶段回归

**Files:** 两端 core_runtime/tests.rs（真实 live-log 排空）；P runtime_tests.rs、新建 `scripts/test_runtime_lifecycle.py`；S/P 验证记录。复用 P `scripts/test_autostart.py` 的 ctypes 调用形状和隔离数据目录方式，不改发布打包文件。

- [ ] **RED：** native 单元测试中让 blocking work 在 barrier 上等待；请求 shutdown 后必须尚未返回，释放 barrier 后才进入 Retired。正常 abort 的 async command 同样 await 完成；关闭后新 invoke 被拒绝，poll_events 保持既有非阻塞语义。
- [x] **真实日志用例：** S/P 均用 tempfile 检查生产者最后一条 live-log 记录在 shutdown 后落盘且顺序正确；P 最新全量测试再次通过。
- [x] **实现 ABI 回归脚本：** 每个子进程使用独立数据目录及本次构建 DLL，实际调用设置读取、订阅/退订、shutdown 和 `FreeLibrary`，并通过 `GetModuleHandleW` 确认卸载。Windows 隔离子进程两次通过；其他 OS 未验证。
- [x] **构建及运行：** P 按隔离数据目录和本次构建的 `native/target/debug/otools_ai_switch_native.dll` 运行 `python -I scripts/test_runtime_lifecycle.py`；Windows 两个独立进程均通过。未覆盖已安装插件 DLL，未操作真实用户数据。
- [x] **自动化 GREEN：** S `pnpm rust:check`、`pnpm server:check`、`pnpm rust:test` 通过（2677 passed、20 ignored）；P `cargo check --manifest-path native/Cargo.toml` 通过，最新 `cargo test --manifest-path native/Cargo.toml --lib` 为 2377 passed、0 failed、7 ignored。路由代理完整测试模块 380 passed、0 failed、1 ignored。`cargo fmt --all -- --check` 未通过，报告大量既存跨文件格式差异；未运行格式化以免改动无关文件。
- [ ] **真实宿主 UI：** 已发现本机 `OTools Panel` 窗口，但未共享给代理，无法安全读取或操作；需用户在 Computer use 中共享该窗口并允许 Read & act，再验证面板关闭/重开。独立版面板及其他 OS 也未验证。阶段保持未完成，不提交/推送/发布，不开始后续同步任务。
