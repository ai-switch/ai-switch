# OAuth 真实 Provider Adapter 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 为 Claude、Gemini、Grok 提供与 OT 基线同等的真实授权/登录、取消、状态、凭据整理与账号池导入；不移植 Terminal OAuth adapter。

**Architecture:** 以 OT 的 provider adapter 与 `CodexOAuthRuntime` 生命周期作为行为源，复用目标版现有 session/command transport、凭据解析和 `credential::import_account` 事务。所有 vendor 共用取消/超时/清理/一次性导入规则，不再让 `StagedOAuthRuntime` 仅创建永远等待的 plan 状态。

**Tech Stack:** Rust、Tokio、Tauri commands、Reqwest、Serde、SQLite、React、Vitest。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 全局约束

- 功能源 OT：`d2133d9a308586bc6307f7402f4c35c707009fe6`；目标与工作区保护要求见总计划。
- 行为参考：OT `native/src/services/codex_oauth/providers/{cli,gemini}.rs`、`native/src/services/gemini_oauth.rs`、`native/src/services/grok_oauth.rs`、`native/src/core/subscription_login.rs` 与 `src/components/accounts/OAuthImportPanel.tsx`。
- 不移植 `providers/terminal.rs`，不删除独立版 Vibe/terminal subsystem。
- 授权访问 token、refresh token、CLI stdout/stderr 中的凭据不得写诊断或 error；OAuth 错误对 UI 返回脱敏 code/message。
- 各 provider 的官方 endpoint/client id/redirect/PKCE/state 校验从 OT 版本迁移；不得信任远程输入覆盖 token endpoint 或 redirect host。
- 取消/超时必须终止 child process、关闭 callback listener、清除临时 token/config dir，且任务不得晚到导入账号。
- OAuth 成功先按 UI 明确流程展示/确认，再由 `credential::import_account` 事务写目标账号池；不直接修改 provider 文件。
- Rust 测试走 `CARGO_TARGET_DIR=target-codex`，不新建 target 通道。

## Review Focus

1. OAuth state 不匹配、callback host/path 错误、过期 callback 被拒绝——测试 `callback_rejects_invalid_state_and_wrong_origin`。
2. 用户取消/应用退出/timeout 后临时目录和进程被清理，无数据库写入——扩展 `cancel_waits_for_cleanup_without_importing`。
3. token endpoint 返回错误/非法 JSON 不泄露 response body 或凭据——测试 `provider_errors_are_redacted`。
4. refresh token rotation 保留并更新账号密钥/配置——分别测试 Gemini/Grok rotation。
5. 重复 status poll/cancel 不重复导入，已有登录文件的导入仍兼容——测试 `successful_oauth_import_is_once_only` 与 subscription-login tests。

---

### Task 1:统一 Provider 类型与 adapter 接口

**Files:**
- Modify: `src-tauri/src/services/codex_oauth/mod.rs`
- Modify: `src-tauri/src/services/codex_oauth/process.rs`
- Modify: `src-tauri/src/services/codex_oauth/providers.rs`
- Create: `src-tauri/src/services/codex_oauth/providers/cli.rs`
- Create: `src-tauri/src/services/codex_oauth/providers/gemini.rs`
- Modify: `src-tauri/src/services/codex_oauth/tests.rs`

**接口：** 将 OT `OAuthVendor`、`StartCodexOAuthInput`、status/phase 和 `LoginProcess` contract 合入目标 runtime；provider factory `login_process(vendor: OAuthVendor) -> Result<Box<dyn LoginProcess>, AppError>` 只创建 Codex/Claude/Gemini/Grok 的官方流程。已有 `CodexOAuthMethod`（browser/device_code）保持序列化兼容。

- [x] 先为 vendor 到 provider factory 的合法/非法组合、无 CLI、方法不支持写单元测试；确认 RED。
- [x] 移植 OT adapter files，排除 `terminal.rs`；对 target 的已有 Codex process 保留其工作实现，按 OT trait 对齐。
- [x] 固化 Claude CLI isolated config dir、Gemini PKCE callback、Grok official CLI/OAuth 启动参数的可测试构造函数。
- [x] 运行 `cargo test codex_oauth::providers` 与相关 process tests 确认 GREEN。

### Task 2:把真实任务接入 OAuth session lifecycle

**Files:**
- Modify: `src-tauri/src/services/codex_oauth/mod.rs`
- Modify: `src-tauri/src/services/staged_oauth.rs`
- Modify: `src-tauri/src/commands/oauth_commands.rs`
- Modify: `src-tauri/src/commands/codex_oauth_commands.rs`
- Modify: `src-tauri/src/desktop.rs`
- Modify: `src-tauri/src/web/handlers/mod.rs`
- Modify: `src-tauri/src/services/codex_oauth/tests.rs`

**接口：** `CodexOAuthRuntime::start(pool, input)` 负责所有支持 vendor 的异步任务；`status(session_id)`、`cancel(session_id)` 继续返回统一 status DTO。现有 `start_subscription_oauth/get_subscription_oauth_status/cancel_subscription_oauth` 命令改为委托同一 runtime，不再使用只有 plan 的 Staged runtime。已有 `start_codex_oauth` 命令仍兼容并指定 `vendor=Codex`。

- [x] 写 runtime RED 测试：Claude/Gemini/Grok 启动后进入 waiting、success 进入 importing/imported、取消与 shutdown 不导入、一个 runtime 的并发限制。
- [x] 合并 staged 与真实 runtime 的 session store/lifecycle；将成功时的 credential draft 暴露行为保持与 UI contract 一致。
- [x] 调整 desktop/web command handler 到同一 runtime；保留 `detect/import_subscription_login` 作为已登录本机 CLI 凭据导入功能，不删除 Copilot 支持。
- [x] 确认处理完成后 `JoinHandle`、child/listener 清理与 session 清理顺序可靠；运行 `cargo test codex_oauth`、`cargo test subscription_login`。

### Task 3:补齐 Gemini/Grok 凭据交换与 refresh

**Files:**
- Create: `src-tauri/src/services/gemini_oauth.rs`
- Create: `src-tauri/src/services/grok_oauth.rs`
- Modify: `src-tauri/src/services/mod.rs`
- Modify: `src-tauri/src/services/route_proxy_service.rs`
- Modify: `src-tauri/src/core/subscription_login.rs`
- Test: 两个 OAuth service 文件的 inline tests

**接口：** 从 OT 对齐 `refresh_gemini_credential(client, secret, config)`、`refresh_grok_credential(client, secret, config)` 的输入/输出语义；保留 target route-proxy 已存在的 provider refresh 调用点。授权 code 交换返回目标账号池可导入 credential/config payload。

- [x] 写 token exchange/refresh fixture 测试：PKCE/code verifier、有效 access token 不刷新、过期 token 交换、refresh token rotation、错误响应脱敏；确认 RED。
- [x] 移植 OT 固定端点、payload validation、过期时间解析和字段保留规则；仅允许 test-only endpoint injection，生产端点不可由已导入配置覆盖。
- [x] 在 route-proxy 中只接入需要的 provider refresh 分支，不改其他平台的 refresh 流程。
- [x] 运行 `cargo test gemini_oauth`、`cargo test grok_oauth` 与 `cargo test route_proxy_service` 的定向过滤。

### Task 4:对接前端授权/导入体验

**Files:**
- Modify: `src/components/accounts/OAuthImportPanel.tsx`
- Modify: `src/components/accounts/SubscriptionLoginDialog.tsx`
- Modify: `src/lib/api/client.ts`
- Modify: `src/lib/api/types.ts`
- Modify: `src/lib/oauthImport.ts`
- Test: `tests/OAuthImportPanel.test.tsx`
- Test: `tests/SubscriptionLoginDialog.test.tsx`
- Test: `tests/oauthImport.test.ts`

- [x] 添加 UI 测试覆盖 Claude/Gemini/Grok provider 选择、授权 URL 白名单、打开授权、状态轮询、取消、失败重试和成功草稿确认；确认 RED。
- [x] 以 OT `OAuthImportPanel` 行为为基准移植控制状态机，调用统一 runtime commands；UI 显示 generic error，不显示 credential JSON/CLI raw output。
- [x] 将成功 credential 仅交给显式导入/草稿确认路径；不在轮询 success 时隐式写账号池。
- [x] 运行 OAuth 相关 Vitest、`pnpm typecheck`。

### Task 5:OAuth 全链路回归

**Files:**
- Modify: `src-tauri/src/services/codex_oauth/tests.rs`
- Modify: provider-specific Rust tests
- Modify: OAuth React tests

- [x] 为每个 adapter 增加离线 mock callback/token server 测试；不访问真实账号或真实 vendor。
- [x] 验证启动->取消、启动->过期、启动->成功->一次导入和 app shutdown 路径；验证 session 内无重复导入。
- [x] 运行 `pnpm typecheck`、OAuth Vitest、PowerShell 设置 `$env:CARGO_TARGET_DIR='target-codex'` 后的 `pnpm rust:check`、`pnpm rust:test`、`git diff --check`。


## 续接实施记录（2026-12-04）

真实provider、统一lifecycle/prepare-only、refresh rotation与显式草稿流程已实施。Tasks 1–4 已按现有 RED/GREEN 证据核对，不重做已完成操作；Task 5 的最终跨模块验证已全部通过，详细结果见最终验收表。

本批完整字段/功能保留清单、作者复核、裁定与人工验收边界见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交/推送/升版本；保留 `.superpowers/sdd/` 证据与原有 `.zcode/`。

### 最终验收（2026-12-04）

本计划 Tasks 1–5 完成：真实 Codex/Claude/Gemini/Grok lifecycle、prepare-only草稿、Gemini/Grok refresh和本机只读准备已接入。离线流程包括原Codex协议fixture、Claude PTY、Gemini loopback HTTP、Grok pipe/native store/取消。真账号登录未运行；不移植Terminal OAuth adapter。

- 前端最终：135 文件 / 1426 passed；Gateway/订阅/导航 30 passed；设置/插件/SaaS 边界 53 passed。
- Rust 最终：2613 passed / 15 ignored / 0 failed；main/doc-tests通过。15 ignored中2项为由父测试显式运行的fixture child，其余13项是既有人工/外部资源测试。
- 最终 typecheck/build/rust:check/server:check、发布manifest 64/64、定向rustfmt及git diff --check通过；70个产品/测试文件与最终源码快照一致。
- 最终是作者自审，未委派独立reviewer；保留明确能力边界与未实测项，详见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交、推送、改版本或tag。
