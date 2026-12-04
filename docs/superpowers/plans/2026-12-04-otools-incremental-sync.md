# OT 最新提交增量移植实施计划

> 沿用已批准的 OT-first 方案 A，由当前实现者执行，不创建分支/worktree；不启动原计划待处理任务。

**目标：** 移植已核实的插件版最新主线相对原冻结基线的三组业务增量，同时保留独立版既有功能。

**架构：** 不重写现有功能和数据底座；配置写入器、请求头按插件版增量合并；请求日志界面采用插件版最新实现；桌面与 Web 共用筛选契约并接入现有用量服务。

**技术栈：** Rust、Tauri、React、TypeScript、Vitest。

**设计文档：** `docs/superpowers/specs/2026-12-04-otools-incremental-sync-design.md`

## 全局约束

- OT 增量：`d2133d9..c97a843`（完整 SHA 见设计）；OT 仓库只读。
- 目标 main HEAD `2abed58` 加既有脏文件；只合并对应功能，不覆盖无关差异。
- 不复制版本号/发布元数据，不提交/推送/打 tag，不全仓格式化；Rust 只用既定 AI target 通道。
- 每个行为测试先 RED 后 GREEN；最终执行完整前后端验证。

### Task 1: Gemini CLI 配置、身份头与 UA 预设

**Files:** `src-tauri/src/adapters/route_config/json_agent.rs`、`src-tauri/src/services/route_proxy_service.rs`、对应 Gemini 测试（独立模块或现有 tests）、`src/lib/accountUserAgent.ts`、`tests/accountUserAgent.test.ts`、`tests/AccountsScreen.test.tsx`。

- [x] 先移入 OT 新增 Gemini writer、模型去前缀/旧托管清理、上游身份默认与覆盖顺序、UA 预设测试，执行并确认缺失行为 RED。
- [x] 合并 Gemini 增量；保留目标版 Claude 分支和 Task 4 请求链。
- [x] 执行 writer/Gemini/UA/AccountsScreen 聚焦测试，确认 GREEN。

### Task 2: DeepSeek Harness CLI 多文档写入

**Files:** `src-tauri/src/adapters/route_config/deepseek_harness.rs`、`mod.rs`、`src-tauri/src/database/repositories/target_repository.rs` 及相应 writer/service 测试。

- [x] 移入 OT ACP/web companion、CLI 一次写三文档、Desktop 隔离测试，确认 RED。
- [x] 合并 writer 和 target 注册，保持目标版 input 类型兼容与既有配置保留。
- [x] 执行 DeepSeek、注册/route-config 聚焦测试，确认 GREEN。

### Task 3: 请求日志独立页、服务端筛选与表格修复

**Files:** `src/components/accounts/RequestLogPanel.tsx`、`UsageOverviewPanel.tsx`、`src/screens/RequestLogScreen.tsx`、`src/App.tsx`、`src/components/layout/AppLayout.tsx`、`src/lib/{agentClients,usageMetadata,usageView,i18n}.tsx?`、`src/lib/api/{client,types}.ts`、`src-tauri/src/{core/usage_overview.rs,services/usage_overview_service.rs,commands/usage_stats_commands.rs,web/handlers/mod.rs}`、请求日志/统计页/API/导航相关测试。

**接口:** `getUsageOverview` 增加可选筛选（`includeSessionOnly/clientKey/accountKey`）；统计页兼容调用包含全部会话，请求日志显式传 false。Rust 核心统一执行筛选后汇总/分页；`account_options` 在账号筛选前生成，账号键优先稳定 credential ID，缺失时 name/unassigned 回退。

- [x] 用 OT 最新请求日志交互/表头对齐测试和服务端筛选测试确认 RED。
- [x] 移植 OT 请求日志页、共享 helpers、导航/i18n 和筛选；统计页去日志但保留独立版 CSV/额度/订阅能力。
- [x] 桌面和 Web 参数接到同一核心；验证分页前筛选、同名/删除账号以及无网关会话显示。
- [x] 聚焦测试 GREEN 后运行 `pnpm typecheck`、`pnpm test:run`、`pnpm rust:check`、`pnpm rust:test`、`git diff --check`；记录验收和未完成范围。

## 最终验收（2026-12-04）

三项增量均完成。Fresh-context 审查两项 Important 已补回归并修复，无剩余阻断项或 Minor。最终前端 130 文件 / 1358 项通过，Rust 2558 通过 / 13 忽略 / 0 失败；typecheck/build/rust:check/server:check 通过。详细边界、裁定与结果见 `docs/validation/2026-12-04-otools-incremental-sync.md`。不提交、推送或启动旧计划后续任务。
