# 内置脚本协议与执行链实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让 OT 当前 manifest 中的内置 JS 脚本通过 OT `policy/onRequest/onResponse/onStreamEvent` 协议在独立版真实请求链执行，而不只是作为嵌入资源存在。

**Architecture:** OT `plugin_middleware.rs`、`builtin_plugins.rs`、`scripts/manifest.json` 与 `sdk.js` 是协议/行为源；将其移入独立版 QuickJS middleware，并适配目标版 route-proxy 请求、响应、流和恢复阶段。目标版 `handle(event,config,host)` 作为兼容协议暂留，pipeline 与隐私处理继续由独立版承接。

**Tech Stack:** Rust、QuickJS/rquickjs、Serde JSON、Tokio、Reqwest、现有 middleware/route-proxy 测试。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 全局约束

- OT 基线：`d2133d9a308586bc6307f7402f4c35c707009fe6`；目标基线与既有工作区保护规则见总计划。
- 以 OT `native/src/services/plugin_middleware.rs`、`builtin_plugins.rs`、`builtin_plugins/scripts/**` 为行为源；当前目标已有脚本副本，不重复覆盖或丢弃其工作区差异，逐文件比较后只修复协议/内容差异。
- 必须保留 QuickJS 栈/中断/脚本字节限制；禁止向 JS 暴露凭据、任意文件系统、进程启动或未约束网络。
- 外部图片抓取必须保留现有 SSRF 防护、redirect 禁止、DNS/IP 校验、超时与响应体大小限制。
- 所有 middleware error/timeout 遵循 OT 的 fail-open 语义；业务 policy 不合法时回退明确默认值，不因 JS 异常中断请求。
- Rust 验证选择既定 AI 通道：`$env:CARGO_TARGET_DIR='target-codex'` 后执行 cargo/pnpm Rust 检查；不创建额外 target。

## Review Focus

1. OT `policy()` 缺失或返回错类型时使用安全默认 policy——测试 `policy_hook_ignores_missing_and_invalid_results`。
2. hook 抛错、超时、返回 invalid JSON 不改变原始请求/响应——测试 `middleware_hook_fails_open_without_mutating_body`。
3. response/stream hook 不得将请求期的 header/bytes effect 错用到响应——测试 `hook_effects_are_scoped_to_supported_stages`。
4. 未授权的 `http.fetch`、危险地址和重定向被拒绝——扩展 `plugin_middleware` SSRF/capability 测试。
5. 老的 `handle` 脚本仍可被现有 pipeline 调用——测试 `legacy_handle_contract_remains_compatible`。

---

### Task 1:同步 descriptor 与 manifest 契约

**Files:**
- Modify: `src-tauri/src/services/builtin_plugins.rs`
- Modify: `src-tauri/src/models/pipeline.rs`（仅当 OT descriptor 字段需要 wire compatibility）
- Modify: `src-tauri/src/services/builtin_plugins/scripts/manifest.json`
- Test: `src-tauri/src/services/builtin_plugins.rs`（单元测试）

**接口：** `BuiltinPluginDescriptor` 增补 OT manifest 使用的 `description`、`stage`、`defaults`、`legacy_rules`、`api_version`、`hooks`、`stages`、`capabilities`、`policy_domain`、`rule_editor`、`class_limits_editor` 等可选/默认字段；`list/get/embedded_script` 按 manifest id 返回同一 descriptor/source。

- [x] 新增测试，解析 OT manifest 并断言 manifest descriptor 数量、唯一 id、source 文件映射和配置默认值一致；先确认 RED。
- [x] 将 OT 版本 `manifest.json` 作为字段/顺序语义基准与现有副本比较，更新 target descriptor 及缺项。
- [x] 校正 embedded source ids，包括 response 与 schedule 的 lane/stage 命名，不做破坏现有持久化 chain id 的重命名。
- [x] 运行 `cargo test builtin_plugins`（PowerShell 设置 `CARGO_TARGET_DIR=target-codex`）确认 GREEN。

### Task 2:实现 OT hook 契约 QuickJS adapter

**Files:**
- Modify: `src-tauri/src/services/plugin_js_host.rs`
- Modify: `src-tauri/src/services/plugin_host.rs`
- Modify: `src-tauri/src/services/plugin_contract.rs`
- Test: `src-tauri/src/services/plugin_js_host.rs`（单元测试）

**接口：** 增加 `execute_ot_hook(script: &str, hook: &str, body: &Value, context: &Value, config: &Value) -> Result<OtHookResult, String>`；`OtHookResult` 含 JSON body、可选 raw bytes、header mutations。支持 `policy(config,ctx)`、`onRequest(body,ctx)`、`onResponse(body,ctx)`、`onStreamEvent(event,ctx)`，并允许脚本缺少当前 hook 时返回原值。

- [x] 每种 hook 各写一个最小行为测试，并为 missing hook、异常、无限循环和无效返回加失败断言；确认 RED。
- [x] 在受限 QuickJS context 中实现 OT hook 名称/参数/返回格式适配，保留现有 `execute_script` 的 `handle` 协议入口。
- [x] 测试 raw bytes/header tag 仅在合法 hook 返回时解析；异常和非法类型返回错误供调用层 fail-open。
- [x] 运行 `cargo test plugin_js_host`、`cargo test plugin_host` 确认 GREEN。

### Task 3:补齐受限 host 能力

**Files（实际收尾范围）：**
- Modify: `src-tauri/src/services/plugin_middleware.rs`
- Modify: `src-tauri/src/services/plugin_js_host.rs`
- Modify: `src-tauri/src/services/plugin_host.rs`
- Modify: `src-tauri/src/services/plugin_contract.rs`
- Modify: `src-tauri/src/services/failure_rules.rs`（仅注册隔离子模块，旧规则模型不变）
- Create: `src-tauri/src/services/failure_rules/ot.rs`
- Reuse: `plugin_actions.rs` 的配额、现有 `brotli_codec.rs`、已嵌入的 OT `scripts/sdk.js`，无需重复改写其内容。
- Test: 上述 host / middleware 文件中的聚焦单元测试。

**接口：** JS host 能力按 descriptor `capabilities` 白名单提供：`compressBrotli/decompressBrotli`、受限 `fetchAsDataUrl`、`matchRules`、log；任何不在 manifest 声明且宿主未实现的能力拒绝并记录脱敏诊断。

- [x] 先写 Brotli round-trip、rule matching、public image data URL、私网/loopback/redirect/超体积拒绝测试；确认缺失能力测试 RED。
- [x] 从 OT 实现移植能力语义，复用目标版现存安全 fetch/image MIME helper 与 Brotli codec；不开放凭据/文件/进程 API。
- [x] 对每个 capability 验证 manifest 声明、插件请求和 host 实际允许三方一致。
- [x] 运行 `cargo test plugin_middleware` 与相关 host tests 确认 GREEN。

**收尾约束与验证口径：**
- 内置能力绑定插件 ID、可信嵌入源码与 manifest 声明；自定义脚本不能借用内置 ID 获取权限。
- OT context 加载已有 SDK；OT OR/AND 规则语义独立实现，不替换独立版旧 recovery 规则。
- JS 保留 256 KiB 脚本、256 KiB 栈、64 MiB 内存与 50ms 中断预算；只扣除受限图片抓取等待，每 hook 最多 16 次原生能力调用。
- 图片入口验证全部 DNS 结果并固定连接地址；禁代理和重定向，3 秒超时，16 MiB 流式上限；测试使用受控本地 HTTP 响应与独立公网地址筛查，不依赖外网图片站。
- 完成此任务不等于完成真实 route-proxy 接线；Task 4/5 不在本次中断恢复范围内。

**验证结果（2026-12-03，Task 3 已完成）：**
- 聚焦 `services::plugin_`：52 项通过；覆盖 SDK、可信源码授权、防 ID 冒用、Brotli、错误规则、图片传输边界、内存/超时/调用配额与脱敏诊断。
- 最终代码 `pnpm rust:check` 通过；`pnpm rust:test`：2513 项通过、13 项忽略，main / doc-tests 通过。
- 定向 rustfmt 与 `git diff --check` 通过；编译仍有其他警告，本次新增的原子 API 弃用警告已消除。
- RED→GREEN 证据及完整日志保存在本计划的 `.superpowers/sdd/2026-12-03-builtin-script-protocol/`。
- 未提交、未推送；Task 4/5 保持未开始。

### Task 4:把脚本执行接到真实 route-proxy hooks

**Files:**
- Modify: `src-tauri/src/services/plugin_middleware.rs`
- Modify: `src-tauri/src/services/builtin_plugins.rs`
- Modify: `src-tauri/src/services/route_proxy_service.rs`
- Modify: `src-tauri/src/services/plugin_contract.rs`、`plugin_host.rs`、`plugin_js_host.rs`（生命周期 hook、旧 handle 名称适配和 SDK transform envelope）
- Modify: `src-tauri/src/database/repositories/route_credential_repository.rs`（仅增加已解析策略入口，复用原账号/模型事务）
- Add: `src-tauri/src/services/route_proxy_service/plugin_pipeline.rs`（真实阶段适配器，避免重排主文件）
- Test: `src-tauri/src/services/route_proxy_service/plugin_pipeline_tests.rs`（通过原 tests 模块 include 的集成单元测试）

**接口：** 增加 OT 对齐入口 `lifecycle_hook(id,hook,event,context)`、`policy_hook(id,config,context)`、`policy_chain(entries,context)`、`apply_chain(pipeline,bytes,stage,context)`；既有 pipeline stage 调用统一经这些入口执行，返回 wire bytes/header changes。policy domain 聚合写入既有失败/stream policy，不重建 route-proxy。

- [x] 为 request body 改写、response body 改写、stream event 改写和 recovery policy 各写 route-proxy 集成测试；确认 RED。
- [x] 将 OT middleware runtime 生命周期/chain 顺序接入目标版 route-proxy 的已存在请求阶段；stage 与 account chain 次序按 OT descriptor。
- [x] 确认禁用的 chain 项不执行、script error fail-open、pipeline passthrough 不执行插件，隐私遮罩仍按目标版既有顺序只执行一次。
- [x] 运行对应 route-proxy 测试与 `cargo test plugin_middleware` 确认 GREEN。

**Task 4 验收（2026-12-04）：**

- 已读取中断前启动的同一轮全量验证，未重复启动：`pnpm rust:check` 通过；`pnpm rust:test` 为 **2542 passed / 13 ignored / 0 failed**，main 与 doc-tests 均通过。
- route-proxy 聚焦回归为 378 passed / 1 ignored，包含全部 29 个 `ot_pipeline_` 测试；plugin services 52/52、catalog 3/3、账号仓储 51/51。
- 已对 Task 4 阶段适配器、生命周期信任边界、隐私还原顺序及测试做最终范围自审；`git diff --check` 通过（仅既有 CRLF 提示）。
- 全量证据：`.superpowers/sdd/2026-12-03-builtin-script-protocol/task-4-rust-check.log` 与 `task-4-rust-test.log`。
- Task 4 完成；Task 5 未开始。未提交、未推送；保留全部前序未提交工作及本计划验证证据。

### Task 5:端到端验证真实内置脚本

**Files:**
- Modify: `src-tauri/src/services/builtin_plugins.rs` tests
- Modify: `src-tauri/src/services/route_proxy_service.rs` tests
- Modify: `tests/PluginsSettings.test.tsx`（仅若 descriptor UI shape 需变更）

- [x] 至少按 manifest 为每个内置脚本的声明 hook 配置 fixture，验证 source 可解析/可加载；请求/响应/stream/recovery lanes 均有真实行为断言。
- [x] 添加 regression：旧 `handle` 脚本、非 JS Rust middleware、PrivacyMaskSettings 与 SaaS settings extension 保持可用。
- [x] 运行 `pnpm typecheck`、相关 Vitest、`$env:CARGO_TARGET_DIR='target-codex'; pnpm rust:check`、`pnpm rust:test`、`git diff --check`。


**Task 5 验收（2026-12-04）：**

- manifest 13 个条目的 19 个声明 hook 均由真实嵌入源码 fixture 覆盖；26 个源码绑定可解析、可加载，旧 schedule / image / response alias 及 handle / Rust host 均有回归。
- 真实代理新增请求 / 响应 / stream / legacy handle 行为断言；修复三个旧 response alias 的错误阶段元数据、普通远程图片的递归栈溢出及两个旧图片 ID 的运行时 metadata 缺失。
- 聚焦：real_scripts 6/6、catalog + Review Focus 11/11、plugin_pipeline 35/35；相关 Vitest 7 文件 / 70 项通过。
- 最终全量：typecheck、build、rust:check、server:check 通过；Vitest 130 文件 / 1359 项通过；Rust **2573 passed / 13 ignored / 0 failed**，main/doc-tests 通过。
- 定向 rustfmt 与 git diff --check 通过；没有改变既定 AI 构建通道，没有放宽栈/中断/内存/网络边界。
- 验收文档：`docs/validation/2026-12-04-builtin-script-protocol.md`。实现与原验证成果已按用户要求在 `main` 本地提交为 `a6b412b`；最终独立审查和 I-1 修复现已收口，详见下方新记录。本次修复随用户要求的后续本地修复提交归档；不开始后续子计划、不推送。

### 最终审查收口（2026-12-04）

- 原审查代理网络错误且未落盘，替代 fresh-context 审查分段保存报告，完成宿主授权、资源/网络边界、真实代理阶段及终局结算的有界检查；原始报告归档为 `docs/validation/2026-12-04-builtin-script-final-review.md`。
- 发现 1 项 Important：HTTP 400 `invalid_grant` 可被脚本 return 提前返回，跳过账号 revoked 结算。真实代理/数据库回归先 RED（`ok` 而非 `revoked`），再通过复用既有永久失败分类器得到 GREEN。
- 新聚焦 36/36；新全量前端 130 文件 / 1359 项、Rust 2574 项 / 13 忽略 / 0 失败；typecheck、build、rust:check、server:check 均退出 0。
- 无剩余确证 Critical / Important / Minor；不对审查报告明确列出的未覆盖动态网络、资源压测、所有分支组合等作通过保证。
- Task 1–5 与本轮审查修复完成；本轮仅 2 个 Rust 文件和相关文档发生变化，未重做前序移植或启动 OAuth / Gateway / Settings / Traffic。
