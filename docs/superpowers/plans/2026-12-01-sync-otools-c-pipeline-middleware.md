# C：流水线、中间件与历史重放实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 移植可配置的路由插件包、三阶段流水线、受限 JS 中间件和可诊断的历史重放，同时保留独立版外部插件运行时。
**Architecture:** 先建立旧配置到流水线的无损边界，再移植包管理与内置脚本；host 单独校验能力/effects，代理只调用一次流水线执行入口。UI、诊断和重放使用同一共享服务，不能另造旁路引擎。
**Tech Stack:** Rust、sqlx、rquickjs、zip、flate2、React、TypeScript、Vitest。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

- 继承总计划 `2026-12-01-sync-otools-recent-major-changes.md`，依赖 A、B；所有参考代码固定源 v0.6.2 提交，不合并其后的余额模拟/音效。
- 源 `native/src/...` 映射为目标 `src-tauri/src/...`；模块名沿用 `models::pipeline`、`models::plugin`、`services::plugin_*`，命令沿用源 `plugin_pack_*`、`builtin_plugin_*`，返回类型与 payload 从固定源复制契约而非猜测。
- 路由插件包与现有外部 Tauri 插件运行时独立：不覆盖 `src/components/settings/plugin-management-settings.tsx`，不改外部插件 ABI/注册表/发布目录约定。
- 配置未知键、禁用实例、排序、透传方向和旧失败策略必须保留；大文件只按块合并。测试不使用真实凭据或外部网络。
- Rust 检查位于 `src-tauri`，设置 `$env:CARGO_TARGET_DIR='target-codex'`；迁移只追加，所有命令经桌面注册/Web 管理鉴权后才开放能力。
- 每个检查点记录真实命令/结果，不自动提交；没有执行或无法执行的项目写明，不打勾。

## Review Focus

- C1/C3：旧配置与新流水线并存时只执行一次，迁移幂等且未知字段不丢失。
- C2：advisory hash 只影响源定义的提示/信任行为，不替代压缩包路径安全，也不削弱 B3 模型的强制完整性校验。
- C3：hook 越权、无限循环、过大输入/effects、敏感信息日志和脚本异常必须受限且可诊断。
- C4：编辑/重排/禁用保存后不重建实例 ID 或清空用户扩展字段；错误配置不自动覆盖旧可用配置。
- C5：同一时间戳事件稳定翻页且不重不漏，重放不会重复扣费或把请求正文写入审计。

### C1：流水线契约与旧配置无损迁移

**Files:** 创建 `src-tauri/src/models/pipeline.rs`、`src-tauri/src/models/plugin.rs`、`src/lib/pipeline.ts`、`tests/otoolsPipeline.test.ts`；修改两端模块注册、`src/lib/api/types.ts` 及当前账号配置读写适配处。源对照 `native/src/models/{pipeline,plugin}.rs`、`src/lib/pipeline.ts`。

**Interfaces:** 沿用固定源导出的参数/返回类型与 `defaultFailurePolicy()`、`createDefaultPipeline(baseUrl = '')`、`migratePipeline(raw, base)`、`resolvePipeline(configJson, baseUrl)`、`failurePolicyFromPipeline(...)`、`writePipelineToConfig(...)`；request/response/schedule 的 hook/实例格式不另造。配置读写继续接受旧字段，保存新配置时保留未知键。

- [ ] 在 `tests/otoolsPipeline.test.ts` 加入 `legacy_config_round_trip_preserves_unknown_keys`、`disabled_instances_keep_order_and_id`、`passthrough_directions_remain_distinct`、`migration_is_idempotent`；用固定源/目标实际旧配置夹具验证，不只比较模拟调用次数。
- [ ] 对旧失败策略和重试开关加入 Rust/TS 对照断言，明确空流水线、缺字段、损坏 JSON 与旧默认值；未迁移配置不能被静默保存成空配置。
- [ ] 运行 `pnpm exec vitest run tests/otoolsPipeline.test.ts` 先观察行为 RED；只引入最小契约脚手架解决编译后，仍须得到针对值/顺序的失败，再实现迁移。
- [ ] 复用源迁移函数和类型，按目标现有配置语义适配读写；不引入不必要数据库迁移，不删除旧读取兼容，记录后续 C3 取代旧执行入口的位置。
- [ ] 重跑上述测试、`pnpm typecheck`、对应 Rust 配置测试；检查两次读写保留未知字段且默认策略等价。
- [ ] 检查点：在矩阵记录配置版本兼容和 C3 单次执行契约，`git diff --check`，不提交。

### C2：插件包、provider presets 与内置脚本

**Files:** 创建 `src-tauri/src/services/plugin_service.rs`、`src-tauri/src/services/builtin_plugins.rs`、`src-tauri/src/services/builtin_plugins/scripts/` 中固定源使用的 JS 文件；修改 `services/mod.rs`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、命令/共享状态与双传输/API 接线。测试放服务内测试模块和 `tests/otoolsPluginPacks.test.ts`。

**Interfaces:** 沿用源 `PluginService` 的 `list/get_detail/install_folder/install_url/uninstall/set_enabled/list_enabled_presets` 及实际签名、包 manifest 和 preset 类型；与 `plugin_pack_*`、`builtin_plugin_*` 一一对应。依赖 `zip = '2'` 的 `deflate`、`flate2 = '1'`，不把安装目录绑定 OTools 包路径。

- [ ] 加入 `plugin_pack_install_lifecycle`、`plugin_pack_advisory_hash_matches_source_policy`、`plugin_pack_disabled_presets_not_listed`，覆盖安装/详情/启停/卸载、损坏清单、重复 ID；advisory 不匹配的结果严格对照固定源，不擅自改成必须通过。
- [ ] 加入 `plugin_pack_archive_cannot_escape_root`：拒绝绝对路径、父级穿越与越界链接，失败不改写已安装包；URL 下载用本地模拟 HTTP 服务，不使用生产地址。
- [ ] 运行 `cargo test --lib plugin_pack_` 与 `pnpm exec vitest run tests/otoolsPluginPacks.test.ts`，从真实服务/分发捕获预期 RED，再移植包管理和内置插件枚举，保留已有外部插件系统。
- [ ] 接到桌面与 server 宿主的显式服务目录和管理授权；Web 不接受“浏览器本地文件夹”的伪路径，未实现的操作保持不支持且说明清楚。
- [ ] 重跑定向测试及 server 无桌面构建，验证启停仅影响未来请求；原外部插件枚举/安装回归测试仍通过。
- [ ] 检查点：登记包命名空间、安装原子性和 advisory 行为证据；`git diff --check`，不提交。

### C3：受限 host、effects 与代理单次执行

**Files:** 创建 `src-tauri/src/services/{plugin_middleware,plugin_host,plugin_actions,plugin_contract,failure_rules}.rs`；创建 `src-tauri/migrations/202611280001_plugin_host_effects.sql`（确认未占用）并追加 checksum；局部修改 `src-tauri/src/services/route_proxy_service.rs`、相关路由配置服务、共享状态、`src-tauri/Cargo.toml`/锁文件。内置实现放 C2 的对应 JS 文件，不重建另一套 Rust 内置处理链。

**Interfaces:** 采用源 `invoke(id, hook, event, context, config) -> HookOutcome`、`validate_action(capabilities: &[String], hook: &str, action: &Value) -> Result<(), String>` 及固定源完整类型；允许的 hook/action、执行/内存/载荷上限按源常量移植并在测试中引用。依赖 `rquickjs = '0.14'` 的 `std/parallel`。沿用 B4 的请求脱敏上下文，不重复处理。

- [ ] 加入 `plugin_host_rejects_missing_capability`、`plugin_host_rejects_wrong_hook_action`、`plugin_host_bounds_execution_and_effects`：覆盖三个阶段、未知 action、无限循环、过量 effects、异常脚本与无权限文件/凭据访问；明确断言拒绝结果和状态零副作用。
- [ ] 加入 `pipeline_legacy_and_middleware_execute_once`、`pipeline_retry_cooldown_failover`、`pipeline_stream_resume_and_cleanup`：真实代理夹具断言每阶段请求/响应结果、尝试次序和单次统计，不仅用 mock 次数代替语义；覆盖旧新配置并存、禁用、透传和断流。
- [ ] 加入 `plugin_diagnostics_and_audit_redact_secrets`：含合成 Key、PII 和正文的输入/异常不得进入日志或 effect 审计，允许字段逐项断言；migration 失败使用 A2 夹具验证原数据可恢复。
- [ ] 运行 `cargo test --lib plugin_host_`、`cargo test --lib pipeline_`、`cargo test --lib plugin_diagnostics_` 记录行为 RED，再引入最小 host、白名单和 effect 持久化；错误回退严格沿用源策略，不容许未经授权 effect。
- [ ] 将旧内置行为逐项转交源内置 JS 链，仅保留一个调度入口；覆盖 B 的隐私与流式保护次序、已有独立版重试和模型映射。重跑定向测试、`cargo test --lib` 和 server 检查。
- [ ] 检查点：审查权限表、资源限制与旧路径删除范围，登记总计划 Review Focus 3/4 的证据；`git diff --check`，不提交。

### C4：流水线编辑器、失败规则、诊断与设置

**Files:** 创建 `src/components/PipelineFlowEditor.tsx`、`src/components/FailureRulesEditor.tsx`、`src/components/HeaderRulesField.tsx`、`src/components/MiddlewareDiagnostics.tsx`、`src/components/common/MarkdownContent.tsx`、`src/components/settings/PluginsSettings.tsx`、`tests/otoolsPipelineEditor.test.tsx`；局部修改账号编辑面板、`src/screens/SettingsScreen.tsx` 与 API wrapper。

**Interfaces:** 编辑器只调用 C1 的解析/保存 helper，插件目录与详情来自 C2，诊断类型来自 C3；沿用固定源组件 props，不新造和服务端不一致的配置形状。设置导航将“路由插件包”和“应用插件”明确区分。

- [ ] 加入 UI 用例 `reorder_preserves_disabled_unknown_config`、`invalid_pipeline_does_not_overwrite_saved_config`、`keyboard_and_narrow_layout_retain_actions`、`diagnostics_show_redacted_errors`；保存后重新加载真实配置序列化结果，断言 ID、顺序与未知键不变。
- [ ] 运行 `pnpm exec vitest run tests/otoolsPipelineEditor.test.tsx` 观察行为 RED；再按源组件分块移植，复用既有弹层/表单视觉规范，不重写 AccountsScreen 或设置外壳。
- [ ] 接入 header/失败规则编辑、内置/包详情和诊断，Markdown 禁止执行不可信 HTML；空列表、加载失败与安装失败可恢复，未授权 Web 操作不显示成成功。
- [ ] 重跑 UI、`tests/otoolsPipeline.test.ts`、`tests/otoolsSyncApiContracts.test.ts`、`pnpm typecheck` 和完整前端测试；手工检查窄屏/键盘/弹层遮挡，无法观察则记录未执行。
- [ ] 检查点：记录两个插件系统可同时使用的证据；`git diff --check`，不提交。

### C5：流量账号余额、历史重放与中间件文档

**Files:** 创建 `src-tauri/src/core/traffic_replay.rs`、`src/lib/trafficReplay.ts`、`tests/otoolsTrafficReplay.test.ts`；局部合并 `src/screens/GatewayScreen.tsx`、相关账号余额展示和 core/命令/API；移植 `docs/plugins/`、`examples/middleware/` 中固定源适用文件及 `scripts/middleware-docs.test.mjs`，按需登记 `package.json` 文档测试脚本。

**Interfaces:** `get_traffic_replay_events_core(pool: &SqlitePool, since: String, until: String, cursor: Option<TrafficReplayCursor>, limit: Option<i64>) -> Result<TrafficReplayPage, AppError>`；默认 limit 100，夹到 1–500，RFC3339 转 UTC，拒绝 since >= until。TS loader/schedule/catalog/recorded-charge/replay-attempt helper 完整名称和签名沿用固定源 `src/lib/trafficReplay.ts`，金额单位不改。

- [ ] 加入 `traffic_replay_stable_cursor_for_equal_timestamps`、`traffic_replay_limit_and_time_validation`、`traffic_replay_does_not_mutate_balance`：同时间戳多页无重漏，限制边界与时区正确，只读重建过程不发送真实上游请求/重复记账。
- [ ] 在 `tests/otoolsTrafficReplay.test.ts` 验证空历史、未知模型/价格、取消重放和错误事件可展示；缺失价格保留未知状态，不凭空生成余额或引入 v0.6.3 模拟功能。
- [ ] 运行 `cargo test --lib traffic_replay_`、`pnpm exec vitest run tests/otoolsTrafficReplay.test.ts` 观察 RED，再移植共享查询/helper/页面，接入管理员鉴权与脱敏事件类型。
- [ ] 更新插件示例里的宿主目录、安装命令和能力边界，移除 OTools SDK 前提；运行 `node --test scripts/middleware-docs.test.mjs`，示例中的 hook/action 必须与 C3 契约一致。
- [ ] 重跑相关完整测试、`pnpm typecheck` 和 server 检查，补齐 C 阶段矩阵；每条能力引用实际测试/人工观察，未执行项保持未验证。
- [ ] 检查点：`git diff --check`，审查无额外 target 目录、无真实流量/凭据工件；不提交，未通过不得进入阶段完成状态。
