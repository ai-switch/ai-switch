# E：OAuth、直连与 Gemini 网关实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 补齐分阶段多供应商 OAuth、官方额度、凭据感知的任意客户端直连和 Gemini 网关/客户端能力，复用 B2 的订阅入口与 B/C 的配置、代理服务。
**Architecture:** OAuth 状态机与官方额度作为共享服务，桌面与 Web 只做鉴权/参数适配；直连目标由注册表按凭据推导并在写文件前复核；Gemini 入站以 Chat 为规范中间表示复用现有协议桥与代理记账。所有写入沿用配置快照与分组回滚，不建立第二套账号存储。
**Tech Stack:** Rust、axum、sqlx、Tokio、reqwest、serde_json、React、TypeScript、Vitest、Testing Library。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

- 继承总计划 `2026-12-01-sync-otools-recent-major-changes.md`，依赖 A、B、C、D；源固定 v0.6.2 提交 `862a0d7febaf073611b1fad83aa9901d5085d80c`，参考 `2dea898`（分阶段 OAuth/官方额度）、`9e29a40`（凭据感知直连）、`201c135`（Gemini 网关与客户端），不混入 v0.6.3 的余额模拟与音效。
- 不启动真实 OAuth、不读取真实令牌、不修改用户正在使用的客户端配置或运行中的数据库；测试使用临时 HOME、合成凭据、模拟回环回调与本地 HTTP 端点。
- 浏览器端不扫描浏览器所在机器的登录文件/配置；只有桌面或服务器宿主可达的操作才暴露，管理命令拒绝算力池 Key、SaaS Key 与受限令牌；`commandSupport.ts` 必须与真实宿主能力同步。
- 不建立第二套账号导入状态机：B2 的检测/显式导入与 E1 的分阶段 OAuth 共用统一账号池与显式保存入口，导入结果只追加草稿，不自动写库。
- 配置、`.env`、auth 文件写入保留注释、引号与未知字段，逐文件快照、失败整组回滚；公开状态只含账号/客户端元数据与哈希，不返回凭据或认证文件内容。
- 迁移只追加、使用 LF 换行、登记 checksum，可从 v0.21.0 升级且不丢历史行；Rust 检查在 `src-tauri` 目录执行并设置 `$env:CARGO_TARGET_DIR='target-codex'`，只使用 dev/AI 两个构建通道。
- 下列均为待执行步骤；每项以真实命令与输出为检查点。不自动提交、不升版本、不打 tag、不推送。

## Review Focus

- E1：取消/卸载/超时/重复提交后的迟到授权不得静默保存；失败保留已收集条目；编辑中的 JSON 不能被授权结果覆盖；回调只接受回环地址、校验 state 与 PKCE，协议错误脱敏。
- E2：官方额度按账号不可变 provider 选择端点，未知/不可用不等于 0；窗口、单位、重置时间与最后刷新时间分别来自真实数据，不互相推导；Gemini 使用官方 Code Assist 协议而非虚构的五小时/每周窗口。
- E3：未知 provider/协议方言不产出目标且不写文件；写前按当前凭据复核 `client_key`/`platform`；Gemini 双文件与 Claude 槽位写入失败整组回滚；状态与诊断不含凭据。
- E4/E5：资源路径模型参与路由且不被 query/body 绕过；原生未知字段与 thought signature 保留，不支持的跨协议内容明确拒绝；Gemini 专属 query 不转发上游、本地 Key 不外泄；Cursor 只显示手动 BYOK，不冒充自动配置。
- 各任务：新增管理命令鉴权不外溢，server 在无桌面依赖时可编译，迁移失败可恢复；未执行项登记“未验证”，不记为通过。

### E1：分阶段多供应商 OAuth 与统一保存

**Files:** 修改 `src-tauri/src/core/subscription_login.rs`、`src-tauri/src/services/codex_oauth/{mod,providers,tests}.rs`、创建 `src-tauri/src/services/codex_oauth/providers/{cli,gemini,terminal}.rs`；修改 `src-tauri/src/web/handlers/mod.rs`、`src-tauri/src/commands/mod.rs`、`src-tauri/src/desktop.rs`、`src/lib/api/{types,client,commandSupport}.ts`；创建 `src/components/accounts/OAuthImportPanel.tsx`、`src/lib/oauthImport.ts`、`tests/OAuthImportPanel.test.tsx`、`tests/oauthImport.test.ts`；按块合并 `src/screens/AccountsScreen.tsx`。源对照 `2dea898`、设计 `2026-11-29-oauth-staged-import-design.md`。

**Interfaces:** 沿用 `OAuthVendor`、`CodexOAuthMethod`、`StartCodexOAuthInput`、`CodexOAuthPhase`、`CodexOAuthStatus`、`ImportedCodexAccount` 与 `CodexOAuthRuntime::{start,status,cancel,shutdown}`；后端 `start_subscription_oauth(input)`、`get_subscription_oauth_status(session_id)`、`cancel_subscription_oauth(session_id)`、`prepare_subscription_login(vendor)`；前端 `startSubscriptionOAuth/getSubscriptionOAuthStatus/cancelSubscriptionOAuth/prepareSubscriptionLogin` 与 `OAuthImportOwner`、`appendOAuthCredentials`、`OAuthImportSnapshot`。保存只走 B2/现有官方导入管线。

- [ ] 加入 `oauth_late_success_after_cancel_is_not_saved`、`oauth_unmount_preserves_collected_drafts`、`oauth_repeated_poll_appends_once`、`oauth_malformed_draft_keeps_pending`、`oauth_local_file_prepare_does_not_import`：覆盖取消后迟到完成、标签页/弹层卸载、重复轮询、编辑 JSON 损坏、本地文件只暂存；断言统一池零写入与草稿可恢复。
- [ ] 加入 `oauth_callback_requires_loopback_state_and_pkce`、`oauth_cli_missing_and_denial_are_safe`、`oauth_timeout_and_shutdown_are_recoverable`，并用合成令牌/邮箱断言日志、状态与错误信息只含允许字段；不运行真实授权、不触碰真实 CLI 登录目录。
- [ ] 运行 `cargo test --lib codex_oauth` 与 `pnpm exec vitest run tests/OAuthImportPanel.test.tsx tests/oauthImport.test.ts tests/AccountsScreen.test.tsx` 观察行为 RED；缺命令/缺类型只能作为脚手架失败，不得代替真实行为失败。
- [ ] 最小移植 provider 感知的认证准备、隔离进程与状态机：Codex 沿用官方 CLI 协议，Claude 用官方 `setup-token` 浏览器流程，Gemini 用 installed-app PKCE 回环，Grok 隔离继承的 `GROK_AUTH`/`GROK_CODE_XAI_API_KEY`；Win PTY 句柄与 Unix 可执行权限按源修正，Unix 运行时不可用则登记限制。
- [ ] 接入统一账号页的 OAuth 标签、可选批次名与编辑 JSON 草稿；成功授权只追加、显式保存才入库，关闭/重开与迟到完成状态由同一 owner 持有；旧 `CodexOAuthDialog` 行为保留为回归。
- [ ] 补齐双传输（桌面注册 + Web 管理鉴权分发）与 `commandSupport.ts` 能力边界，重跑定向测试、`pnpm typecheck`、`pnpm test:run` 与 server 检查；记录 CLI 不可用、真实账户 E2E 未执行的限制。
- [ ] 检查点：在能力矩阵登记 E1 的状态/返回类型与显式保存边界；`git diff --check`，不提交。

### E2：供应商官方额度与刷新

**Files:** 创建 `src-tauri/src/services/official_quota.rs`、`src-tauri/src/services/{gemini_oauth,grok_oauth}.rs`、`src-tauri/src/services/route_quota_service/provider.rs`、`src/lib/officialQuota.ts`；修改 `src-tauri/src/services/route_quota_service.rs`、`src-tauri/src/core/quota_overview.rs`、`src/lib/api/types.ts`、`src/components/accounts/UsageOverviewPanel.tsx`、`src/screens/AccountsScreen.tsx`；创建 `tests/officialQuota.test.ts`。源对照 `2dea898` 的 provider quota 实现与 `docs/superpowers/plans/2026-11-30-provider-quota.md`。

**Interfaces:** 沿用 `OfficialQuotaSnapshot`、`apply_official_quota_snapshot`、`OfficialQuotaWindowDisplay`、`officialQuotaDisplay(credential)`；仅按账号不可变 `provider` 分派端点，沿用 B2 的 `QuotaOverview` 与现有刷新鉴权，不改变统一池身份（`platform=codex`）。

- [ ] 加入 `official_quota_provider_dispatch`、`official_quota_unknown_provider_never_zero`、`official_quota_reset_and_refresh_are_independent`、`official_quota_gemini_buckets_without_onboarding`：断言供应商端点、未知/不可用状态、真实窗口/单位、Gemini tier/project 与逐模型桶，不凭空生成五小时/每周数值。
- [ ] 加入 `official_quota_spend_control_exhaustion_wins`、`official_quota_stale_gemini_refresh_rotates_token`、`official_quota_errors_redact_credentials`：覆盖耗尽支出控制、过期 CLI 凭据刷新与轮换落盘、错误和调试输出脱敏；模拟 HTTP 端点，不触发真实额度请求。
- [ ] 运行 `cargo test --lib official_quota`、`cargo test --lib route_quota_`、`pnpm exec vitest run tests/officialQuota.test.ts` 观察 RED；B2 已通过的额度概览只做回归，不重复制造失败。
- [ ] 最小移植快照模型与映射同步：代理响应更新与规范窗口一致，不使用仓库时间戳交叉填充重置/刷新时间，嵌套 rate_limits 与所选附加窗口的元数据跟随真实分组。
- [ ] 接入账号列表与概览：混合供应商刷新摘要、各窗口独立重置时间和最后刷新时间分别展示；保留既有展示偏好与统一池语义，Gemini 不可用状态明确说明而非推断额度。
- [ ] 重跑定向测试、双传输鉴权、`pnpm typecheck`、`pnpm test:run` 与 server 检查；记录真实登录态未验证、oversized body/部分结果分支未单独覆盖等限制。
- [ ] 检查点：登记额度字段来源与脱敏证据；`git diff --check`，不提交。

### E3：凭据感知的任意客户端直连

**Files:** 修改 `src-tauri/src/models/direct_mode.rs`、`src-tauri/src/services/direct_mode_{service,auth}.rs`、`src-tauri/src/services/direct_mode_service/storage.rs`、`src-tauri/src/adapters/route_config/mod.rs` 及所选 API 适配器、`src-tauri/src/commands/direct_mode_commands.rs`、`src-tauri/src/web/handlers/mod.rs`、`src/lib/api/{types,client,commandSupport}.ts`、`src/components/accounts/DirectModeDialog.tsx`；创建 `src-tauri/migrations/202611300001_client_direct_modes_any_client.sql`（先查重）并追加 checksum、`tests/otoolsDirectMode.test.tsx`。源对照 `9e29a40` 与设计 `2026-11-30-native-agent-direct-mode-design.md`。

**Interfaces:** 沿用 `DirectModeTarget { client_key, client_name, platform, restart_required }`、`DirectModeService::targets(pool, credential_id)`、`DirectModeService::enable(..., credential_id, client_key, platform)`、`getClientDirectTargets(credentialId)`、`enableClientDirectMode(credentialId, clientKey, platform)`；官方映射 `openai→codex`、`claude→claude_code`、`gemini→gemini_cli`、`grok→grok`；方言族 `openai-responses→Codex`、`anthropic→Claude`、`gemini→Gemini`、`openai→Grok/OpenCode/OpenClaw/Hermes`，按 `client_key` 去重且排除伴随文件目标。

- [ ] 加入 `direct_targets_follow_credential_kind`、`direct_unknown_provider_or_dialect_has_no_target`、`direct_revalidates_selected_pair_before_write`、`direct_status_never_exposes_credentials`：官方/API 目标枚举、方言过滤、陈旧 client/platform 拒绝与状态字段白名单；其它客户端/平台组合按适配器注册表推导，不硬编码两种客户端。
- [ ] 加入 `direct_gemini_two_file_rollback`、`direct_claude_slots_use_upstream_to_models`、`direct_route_restore_preserves_user_edits`、`direct_migration_preserves_all_rows`：Gemini settings 与 `.env` 同组回滚、Claude 角色/Subagent/fallback 别名取账号映射的 `to`、官方 Claude 不合成 API 槽位、直连转回路由保留无关配置。
- [ ] 运行 `cargo test --lib direct_mode_` 与 `pnpm exec vitest run tests/otoolsDirectMode.test.tsx tests/AccountsScreen.test.tsx` 观察 RED；迁移夹具复用 A2，先验证原 `client_direct_modes` 行与列不丢失。
- [ ] 最小移植目标发现与写前复核，重建 `client_direct_modes` 去掉两客户端 `CHECK` 并只追加 checksum；凭据/认证文件写入走现有分组事务，无独立 auth 存储的适配器也参与回滚与恢复。
- [ ] 在确认弹窗加入目标选择器：官方账号显示唯一原生目标，API 账号显示兼容客户端；加载/空/错误/单一/多目标状态不可误提交，重启提示准确；后端复核始终权威。
- [ ] 明确双传输边界：宿主文件写入只在桌面或本机 server 宿主下可达并复用管理鉴权，远端浏览器不获得本机配置/登录写入能力；重跑定向测试、`pnpm typecheck`、server 检查。
- [ ] 检查点：记录目标推导、回滚和用户编辑保留证据；`git diff --check`，不提交。

### E4：Gemini 网关入站协议与路由

**Files:** 创建 `src-tauri/src/services/route_protocol_bridge/gemini_chat.rs`、`src-tauri/src/services/route_protocol_bridge/gemini_inbound_tests.rs`，按需对齐 `gemini_schema.rs`；修改 `src-tauri/src/services/route_protocol_bridge/mod.rs`、`src-tauri/src/services/route_proxy_service.rs` 并新建 `src-tauri/src/services/route_proxy_service/gemini_tests.rs`（按功能块合并，不整文件替换）。源对照 `201c135`、设计 `2026-11-29-gemini-gateway-clients-design.md`。

**Interfaces:** 沿用 `GeminiOperation`、`gemini_model_endpoint(path)` 与 `GeminiToChat/Responses/Anthropic` 桥接类型；以 Chat 为规范中间表示组合现有转换器，复用统一模型池、账号选择、重试、鉴权与记账，不新建 Gemini 专用池。

- [ ] 加入 `gemini_inbound_path_and_version_parsing`、`gemini_inbound_tool_and_sse_roundtrip`、`gemini_inbound_preserves_unknown_fields`、`gemini_inbound_rejects_unsupported_parts`：版本/后缀、路径模型、generation/system/image/function 声明与调用结果、usage/finish reason、SSE 文本与工具参数增量、thought signature 与原生字段保留、畸形输入明确拒绝。
- [ ] 加入 `gemini_gateway_path_model_authority`、`gemini_gateway_no_secret_or_query_leak`、`gemini_gateway_models_and_count_tokens`、`gemini_gateway_post_only`：路径别名参与精确路由且不被 body/query 绕过，Gemini 专属 query 不转发非 Gemini 上游，本地 Key 不进入上游，模型列表使用 Gemini 资源名、countTokens 使用本地估算并标注，方法限制正确。
- [ ] 运行 `cargo test --lib gemini_inbound`、`cargo test --lib gemini_gateway` 观察 RED；再按源最小移植桥接与入站路由，保留原生直通流式与现有协议桥语义，不宣称逐 token 翻译。
- [ ] 重跑协议桥与代理全套测试、`cargo test --lib`、`pnpm server:check`；确认统计只记一次、失败规则与 B4 流式还原/C3 流水线单次执行次序不变。
- [ ] 检查点：登记路径模型优先级、支持范围与不支持内容清单；`git diff --check`，不提交。

### E5：Gemini 客户端配置、Cursor 指引与统一接入

**Files:** 创建 `src-tauri/src/adapters/route_config/gemini_env.rs` 与对应测试；修改 `src-tauri/src/adapters/route_config/mod.rs`、配置快照/陈旧检测与目标仓库服务、`src/lib/clientSetup.tsx`、`src/screens/ClientSetupScreen.tsx`、`src/lib/agentClients.ts`、`src/lib/api/commandSupport.ts`；创建 `tests/otoolsGeminiClients.test.tsx`；按 D3 容器分块合并，不整文件覆盖。源对照 `201c135`。

**Interfaces:** Gemini CLI 以 `gemini_cli` 为主目标，隐藏伴随目标只用于快照与分组写入；配置分组按描述符真实平台而非猜测协议族；沿用既有目标 ID、选择/默认值与配置写入服务。Cursor 仅提供可复制的网关 URL、客户端标记 Key 与可选模型。

- [ ] 加入 `gemini_env_merge_preserves_comments_and_quotes`、`gemini_group_write_is_atomic_on_failure`、`gemini_companion_target_is_hidden`、`gemini_client_setup_reports_real_capability`：`.gemini/settings.json` 与 `.gemini/.env` 合并/幂等、畸形文件拒绝、双文件失败回滚、注册表可见性、Gemini CLI/OpenCode 展示与桌面/Web 能力差异。
- [ ] 加入 `cursor_is_manual_byok_only`、`client_setup_never_marks_byok_as_configured`：复制字段与可达性提示不写客户端内部数据库，不在仅复制后标记“已配置”；远程浏览器不能读取本机登录文件。
- [ ] 运行 `cargo test --lib route_config_`、`pnpm exec vitest run tests/otoolsGeminiClients.test.tsx tests/ClientSetupScreen.test.tsx` 观察 RED，再最小移植分组写入、安全引用与客户端指引。
- [ ] 与 D3 容器及 B2/E1 导入入口对齐：Gemini/OpenCode 显示为真实适配器族，Cursor 手动指引包含 Settings > Models 与远程可达限制，未接入状态诚实展示。
- [ ] 重跑相关 UI、API 支持矩阵、`pnpm typecheck`、`pnpm test:run`、`pnpm build` 与 server 检查；实际页面检查窄屏/键盘/弹层，无法观察则登记未执行。
- [ ] 检查点：补齐 E 阶段矩阵（E1–E5 的测试证据、限制与 Web 边界）；`git diff --check`，不提交，未通过不得标记 E 完成。
