# B：统计、订阅与隐私保护实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 对齐 v0.6.2 的用量统计、额度概览、配置还原、订阅登录与 PII 保护，且不接触真实凭据或运行数据库。
**Architecture:** 复用 A 的临时数据库、文件和双传输夹具；共享 core/service 承担行为，Tauri/Web 只做参数、鉴权与错误适配。隐私模型生命周期与请求脱敏分开验收，订阅导入接口供 E1 的统一面板复用。
**Tech Stack:** Rust、sqlx、axum、ort、tokenizers、React、Vitest、Testing Library。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

- 继承总计划 `2026-12-01-sync-otools-recent-major-changes.md`；先完成 A，源固定 `862a0d7febaf073611b1fad83aa9901d5085d80c`，目标基线 v0.21.0，不混入 v0.6.3。
- 本文源路径 `native/...` 映射到目标 `src-tauri/...`；通过固定提交读取源类型、实现和测试，不直接复制大文件或覆盖已有迁移/checksum。
- 测试只用临时目录、合成凭据和模拟下载端点；网络下载、运行时装载、用户文件操作均可注入替身。Web 操作的是服务器宿主，不是浏览器所在机器。
- 新命令连通 `commands/mod.rs`、`desktop.rs`、Web 分发和 API wrapper 后才能宣称双端可用；未完成服务端能力前保留 `commandSupport.ts` 限制。
- Rust 命令在 `src-tauri` 中设置 `$env:CARGO_TARGET_DIR='target-codex'` 后执行；遵循 A1 的分流器检查，只使用 dev/AI 通道。
- 下列都是待执行步骤；不得把计划中的预期结果记为已通过。每项以差异和证据为检查点，不自动提交。

## Review Focus

- B1：会话累计快照、重试与流式终止不得重复累计用量；CSV 的时区、转义和截断标记应与界面一致。
- B2：只检测不导入；只有明确确认才写入账号，配置还原失败保留原文件和快照。
- B3：模型包必须通过完整性校验，取消/删除/预热并发不留下可加载的半成品；诊断不得含令牌、PII 或请求正文。
- B4：跨 chunk 占位符还原、长对话和客户端断连不改变协议语义，失败回退不能悄悄泄露原始敏感信息。
- 各任务：新增管理命令拒绝受限令牌，server 不依赖桌面 AppHandle；真实数据库只有经授权脱敏副本才能验证。

### B1：用量速度、聚合去重与 CSV

**Files:** 修改 `src-tauri/src/database/mod.rs`、`src-tauri/src/database/migration_checksums.txt`、`src-tauri/src/commands/usage_stats_commands.rs`、`src/lib/api/client.ts`、`src/lib/api/types.ts`；创建 `src-tauri/migrations/202611260001_usage_speed_stats.sql`（先确认名称未占用）；按块合并 `src/screens/InsightsScreen.tsx`。测试放对应 Rust 模块及 `tests/otoolsUsageStats.test.ts`。

**Interfaces:** 沿用固定源统计行/聚合返回类型和 `exportUsageCsv(since: string | null, until: string | null): Promise<{content: string; row_count: number; truncated: boolean}>`；wrapper 传 `utc_offset_minutes: -new Date().getTimezoneOffset()`。既有统计 API 的字段不能删除。

- [ ] 为真实统计入口加入 `usage_speed_upgrade_preserves_rows`、`usage_cumulative_snapshot_not_double_counted`：从 v0.21.0 合成数据升级后原行保留；同一会话的累计快照只记增量，重试、缺失速度和流式完成各有断言；先核对 `1ef4aa8`，已具备的行为只做回归。
- [ ] 在 `tests/otoolsUsageStats.test.ts` 验证日期边界、非整小时时区、CSV 逗号/双引号/换行、空结果与截断标记；合成令牌和请求正文不出现在导出中。
- [ ] 运行 `cargo test --lib usage_` 与 `pnpm exec vitest run tests/otoolsUsageStats.test.ts`，确认新增缺失行为出现预期 RED；已有行为直接通过应记录为基线，不制造失败。
- [ ] 从固定源引入新迁移和统计逻辑，重新生成且只追加对应 checksum；如迁移名已占用，采用下一未占用序号并同步测试记录，不重命名既有迁移。
- [ ] 将统计/CSV 接到双传输与 Insights，覆盖管理鉴权和错误返回；重跑上述测试及 `pnpm typecheck`、`pnpm test:run`，记录结果而非假定通过。
- [ ] 检查点：`git diff --check`；在能力矩阵登记去重是否原已存在、迁移文件与实际证据，不提交。

### B2：额度概览、原生配置还原与订阅检测/导入

**Files:** 创建 `src-tauri/src/core/quota_overview.rs`、`src-tauri/src/core/subscription_login.rs` 并在 `core/mod.rs` 注册；修改 `src-tauri/src/services/config_write_service.rs`、既有命令层与双传输接线、`src/lib/api/{client,types,commandSupport}.ts`；创建 `src/components/accounts/SubscriptionLoginDialog.tsx`、`src/components/accounts/AccountStatsPopover.tsx`、`tests/otoolsSubscriptionLogin.test.tsx`。源只读 `native/src/core/{quota_overview,subscription_login}.rs` 及配置还原对应实现。

**Interfaces:** 复用源 `QuotaOverview`、`SubscriptionVendor`、`ImportedCodexAccount`、`ConfigWriteOutcome`；后端 `get_quota_overview_core(pool: &SqlitePool) -> Result<QuotaOverview, AppError>`；前端 `getQuotaOverview()`、`restoreNativeConfig(targetKey: string)`、`detectSubscriptionLogin(vendor): Promise<string | null>`、`importSubscriptionLogin(vendor, batchName, path?): Promise<ImportedCodexAccount[]>`。显式导入交给同一账号服务，不另建 E1 账号存储。

- [ ] 在 core 测试加入 `quota_overview_reset_window_and_stale_data`：核对源固定代码的 24 小时/至少 20% 余量边界比较，测试边界内外、过期与未知额度；只读汇总不得产生账号写入。
- [ ] 加入 `subscription_detect_does_not_import`、`subscription_import_requires_valid_vendor_file`、`restore_native_config_failure_preserves_original`，断言取消零写入、重复导入沿用现有去重、损坏或错误供应商文件不导入、写失败原文件及恢复快照完整。
- [ ] 运行 `cargo test --lib quota_overview`、`cargo test --lib subscription_login`、`cargo test --lib restore_native_config`，先观察未支持命令/行为的 RED；再运行新增 UI 测试确认检测不等于导入。
- [ ] 最小移植共享服务，接入统一配置写入安全边界；浏览器不扫描本机文件，只有已实现且获管理授权的服务器宿主操作才暴露。保留旧受限能力，禁止简单全删 desktop-only 标记。
- [ ] 接入统计弹层和显式导入对话框，路径/错误不携带凭据正文；运行 `pnpm exec vitest run tests/otoolsSubscriptionLogin.test.tsx tests/otoolsSyncApiContracts.test.ts`、上述 Rust 测试及 server 检查，补齐命令鉴权表。
- [ ] 检查点：记录 B2 为 E1 提供的状态/返回类型、恢复失败证据与 Web 支持边界；`git diff --check`，不提交。

### B3：PII 模型下载、运行时和安全状态

**Files:** 创建 `src-tauri/src/services/pii_model/{mod,manifest,download,runtime,decoder}.rs`、`src/components/settings/PiiModelSettings.tsx`、`tests/otoolsPiiModel.test.tsx`；修改 `src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`services/mod.rs`、共享状态/启动/关闭和 API 接线。复用固定源 manifest/下载格式，不自造模型 URL 或哈希。

**Interfaces:** 沿用源 `PiiModelStatusView` 和服务公开类型；`getPiiModelStatus(): Promise<PiiModelStatusView>`、`startPiiModelDownload(mirror?: string | null): Promise<void>`、`cancelPiiModelDownload(): Promise<void>`、`deletePiiModel(): Promise<void>`、`warmPiiModel(): Promise<PiiModelStatusView>`。依赖按源 `ort = '=2.0.0-rc.10'` 的 `std/load-dynamic`、`tokenizers = '0.21'` 的 `onig`；默认不下载或静态链接 ONNX runtime。

- [ ] 加入 `pii_download_rejects_hash_mismatch`、`pii_cancel_removes_partial_not_active`、`pii_delete_during_warm_is_safe`、`pii_runtime_missing_reports_unavailable`：模拟哈希错误、断点/断网、取消、重试和删除/预热竞争，确保只有完整校验成功的模型可激活。
- [ ] 加入 `pii_diagnostics_do_not_leak_sensitive_inputs`：用含合成令牌、邮箱和请求正文的输入/下载错误验证日志、状态和错误仅含允许元数据；此项承担总计划 B3 的敏感信息 Review Focus。
- [ ] 通过现有 API 分发/可注入下载器运行行为测试确认 RED；不把缺依赖编译失败当成完整的行为 RED。定向命令 `cargo test --lib pii_`、`pnpm exec vitest run tests/otoolsPiiModel.test.tsx`。
- [ ] 最小移植生命周期和 manifest 必须校验；在 `app_state.rs`、`desktop.rs`、`server.rs` 注入共享服务并关闭后台任务，不依赖 OTools SDK；UI 区分未安装、下载、错误、可用和运行时缺失。
- [ ] 重跑模型测试、双传输鉴权和 `cargo check --no-default-features --features standalone-server --bin ai-switch-server`；平台/动态库不可用应记录限制，不关闭完整性检查换通过。
- [ ] 检查点：核对依赖与锁文件差异、无自动下载副作用、无真实模型/临时大文件入库；`git diff --check`，不提交。

### B4：脱敏审计、流式还原与长对话保护

**Files:** 创建 `src-tauri/src/services/privacy_mask_service.rs`、`src-tauri/migrations/202611260002_privacy_mask_audit.sql`（先查重）、`tests/otoolsPrivacyMask.test.tsx`；局部修改 `src-tauri/src/services/route_proxy_service.rs`、相关协议流解析模块、数据库 checksum、命令/API、`src/screens/InsightsScreen.tsx`、`src/screens/SettingsScreen.tsx`。源对照 `7b03dac` 与固定源后续修正。

**Interfaces:** 复用源脱敏映射、审计行和回退策略；`getPrivacyMaskInsights(limit = 50): Promise<PrivacyMaskAuditRow[]>`；流式还原在同一请求上下文保存映射。B3 仅管理模型，B4 决定请求保护；C3 接流水线时不得再次运行同一保护阶段。

- [ ] 加入 `privacy_stream_placeholder_split_is_restored`、`privacy_model_failure_obeys_configured_policy`、`privacy_audit_excludes_original_values`，验证分片占位符、模型不可用的明确失败/已声明回退、映射隔离及审计不含原文/令牌；不得自创静默明文回退。
- [ ] 加入 `long_conversation_usage_recorded_once`、`stream_disconnect_cleans_request_state`：覆盖超长历史、部分输出后重试、空 chunk、结束帧与断连；断言事件顺序、usage 单次累计、映射释放，既有累计去重用例复用 B1。
- [ ] 运行 `cargo test --lib privacy_`、`cargo test --lib long_conversation`、`cargo test --lib stream_disconnect` 先观察缺失行为 RED；再按固定源合并最小保护逻辑和新迁移，不清洗或改写历史审计数据。
- [ ] 将隐私设置、模型状态和审计筛选接入现有设置/Insights；`tests/otoolsPrivacyMask.test.tsx` 断言不可用状态、错误恢复和空审计，不用敏感正文充当说明文案。
- [ ] 重跑定向测试、`pnpm exec vitest run tests/otoolsPrivacyMask.test.tsx tests/otoolsSyncApiContracts.test.ts` 及完整相关前后端测试；确认不改变图像模态、原路由重试与外部插件行为。
- [ ] 检查点：矩阵记录 B1–B4 的完成证据、剩余限制和 C3 的单次执行边界；`git diff --check`，不提交，未通过则不标记 B 完成。
