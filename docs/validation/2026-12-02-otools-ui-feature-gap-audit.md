# 插件版 vs 独立版：分叉后功能同步审计

日期：2026-12-02
范围：插件版 `D:\Repos\xyito\otools\otools-ai-switch`（OT），独立版本仓库（target）
基线：独立版通过 `7defcf1`(v0.1.1)、`15561e9`(v0.1.2–0.1.4)、`59e9324`(v0.1.6–0.1.8) 三个同步提交吸收到 OT v0.1.8；本次会话又同步了 v0.6.2/v0.6.3 的功能与部分 UI。
审计范围：OT v0.1.8（tag `cb4f411`）→ HEAD（`c11a472`）共 60+ 提交。
方法：只读对比——源文件清单、web 命令注册、前端 API 导出、组件/服务函数清单、关键功能标记。

## 结论摘要

功能与 UI 仍有**系统性缺口**，集中在四类：
1. **账号列表的详情浮层**（模型映射详情、请求统计详情）完全未实现；
2. **直连模式**的凭据感知多目标发现/选择 UI 未实现（后端目标发现命令在，但服务层 `targets()`/`enable_for_home_target()` 与目标选择对话框缺失）；
3. **OAuth provider 真实 adapter**（CLI/Gemini/Terminal、Gemini/Grok OAuth）缺失，只有状态机与草稿层；
4. **内置 JS 中间件**虽有 QuickJS 宿主，但只有 3 个桩脚本，插件版 24 个真实脚本未移植。

## 一、用户点名领域（重点）

### 1.1 账号编辑 / 账号列表详情（对应 OT `8a81b00`、`5d791c8`）

| 功能 | OT | 独立版 | 证据 |
| --- | --- | --- | --- |
| 账号行「模型映射详情」悬停浮层（完整 mapping 列表） | 有 | **无** | OT `AccountsScreen.tsx` 中 `AccountStatsPopover label="模型映射详情"`、`displayMappings`、`完整模型映射`；独立版 `AccountsScreen.tsx` 相应字符串 0 处 |
| 账号行「请求统计详情」浮层（请求数/成功率/耗时） | 有 | **无** | OT `请求统计详情`；独立版 0 处 |
| 官方额度展示 `officialQuotaDisplay` | 2 处 | **0** | OT AccountsScreen；独立版 0 处 |
| 账号详情浮层遮挡修复 + 模型映射悬停列表 | 有 | **无** | OT `AccountStatsPopover.tsx` 124 行（通用 portal 浮层）；独立版 39 行（仅额度文本），接口与职责都不同 |

说明：独立版 `AccountStatsPopover` 是专用额度文本组件，OT 是通用浮层容器；之前 UI 同步时因"接口不兼容"回退，导致这两个浮层功能未接入。

### 1.2 直连模式（对应 OT `9e29a40`）

| 功能 | OT | 独立版 | 证据 |
| --- | --- | --- | --- |
| 凭据感知目标发现 `DirectModeService::targets()` | 有 | **无**（仅独立 `direct_mode_targets.rs::targets_for`） | OT `native/src/services/direct_mode_service.rs` 有 `pub async fn targets(...)`；独立版该函数 0 处 |
| 按目标客户端写入 `enable_for_home_target()` | 有 | **无** | 同上函数清单对比 |
| 多客户端组写入 `write_route_group()` | 有 | **无** | 同上函数清单对比 |
| 直连对话框多目标选择（targets 数组、加载态、错误重试、客户端下拉、无可用目标提示） | 有 | **无** | OT `DirectModeDialog.tsx` 113 行（`targets`/`targetsLoading`/`onRetryTargets`/`select aria-label="直连客户端"`）；独立版 65 行（单一 `clientName`，无选择） |
| 账号页调用 `getClientDirectTargets` / `onRetryTargets` | 2 / 1 处 | **0 / 0** | OT AccountsScreen；独立版 0 处 |

说明：独立版已注册 `get_client_direct_targets` 命令并有 `direct_mode_targets.rs`，但 UI 对话框和服务层写入路径仍是旧的单客户端模式，形成"后端有能力、前端没接上"。

## 二、OAuth 与登录

| 功能 | OT | 独立版 | 证据 |
| --- | --- | --- | --- |
| CLI / Gemini / Terminal OAuth adapter | `providers/{cli,gemini,terminal}.rs` | **缺失** | OT `codex_oauth/providers/` 下 3 个文件；独立版 `codex_oauth/` 只有 `credential.rs`/`mod.rs`/`process.rs`/`providers.rs`/`tests.rs` |
| `providers.rs` 实现规模 | 384 行 | 80 行 | 独立版是 plan/接口，非真实 adapter |
| `gemini_oauth.rs` / `grok_oauth.rs` | 236 / 215 行 | **缺失** | 目标文件不存在 |
| OAuth 面板授权地址白名单校验（防钓鱼 `safeAuthorizationUrl`） | 有 | **无** | OT `OAuthImportPanel.tsx`；独立版 87 行只有简单 `startSubscriptionOAuth` |
| 本机 CLI 凭证读取 `prepareSubscriptionLogin` / `readLocal` | 有 | **无** | 同上；OT `OAuthImportPanel` 197 行 |
| 授权取消/重试/轮询状态机、自动打开浏览器 | 有 | 简化 | OT 有 `generation`/`cancelRequested`/`timer`/`opened` 完整状态机；独立版无 |
| `SubscriptionLoginDialog` | 163 行 | 117 行 | 独立版缺 `open` 等能力，状态模型不同 |

## 三、内置 JS 中间件（插件运行时）

| 功能 | OT | 独立版 | 证据 |
| --- | --- | --- | --- |
| QuickJS 宿主 | 有 | 有（本次会话补 `plugin_js_host.rs` + rquickjs） | — |
| 真实内置脚本 | **24 个** | **3 个桩脚本** | OT `native/src/services/builtin_plugins/scripts/*.js` 24 个；独立版 `builtin_plugins.rs::embedded_sources()` 仅 3 个一行函数 |
| 具体缺失脚本 | compression / contentRejection / customToolCompat / forceReasoning / imageLimit / imageProcessing / inlineRemoteImages / requestHeaders / turnReminder / crossResourceStrip / encryptedContentCleanup / cooldown / errorStatus / failover / retry / semanticThreshold / streamContinue / streamPrelude / streamSalvage / accountHealth / failure-rules.json / manifest.json / sdk.js 等 | 无 | 同上 |
| `builtin_plugin_list/get/chain_validate/test_rules` 命令 | 有 | **无** | web handlers 命令差集中 these |
| `plugin_middleware.rs` 规模 | 1748 行 | 195 行 | 独立版是最小实现，OT 是全功能链路 |

说明：运行时已具备，但缺少真实脚本意味着流水线编辑器的"内置中间件"实际不可执行有效逻辑（只有 3 个 no-op 桩）。

## 四、流量页与统计

| 功能 | OT | 独立版 | 证据 |
| --- | --- | --- | --- |
| live / replay 模式切换 | 有（8 处 `mode === "live"`） | **无** | OT `TrafficScreen.tsx` 456 行；独立版 256 行 |
| `buildTrafficReplayCatalog` / `replaySpeed` / `getRecordedCharge` 金额展示 | 有 | **无** | OT `trafficReplay.ts` 96 行 / 独立版 70 行且无 `buildTrafficReplayCatalog` |
| `UsageOverviewPanel` 规模 | 1047 行 | 786 行 | 独立版 `quota` 标记 6 vs OT 20、`刷新` 0 vs 4 |
| `InsightsScreen`（脱敏审计展示页） | 有 | **缺失文件** | OT `src/screens/InsightsScreen.tsx`；独立版无 |
| `GatewayScreen`（网关状态页） | 有 | **缺失文件** | OT `src/screens/GatewayScreen.tsx`；独立版无 |

说明：独立版流量重放的数据源与 OT 不同（usage 记录 vs proxy 请求日志），不能整文件替换；但 live/replay 切换 UI 属界面功能，未同步。

## 五、界面/导航（部分已在本轮 UI 同步中处理）

| 功能 | 状态 |
| --- | --- |
| 流水线编辑器、插件包设置、供应商筛选、Markdown 渲染 | 本轮已替换为 OT 完整实现 |
| 智能体页（设计稿列表行、Trae 配置） | 本轮已替换为 OT 实现，并保留独立版专属面板 |
| 设置页 `activeTab` 含 logs/plugins、insights 入口 | **未同步**（独立版用 activeSection，无 insights 入口） |
| `useFlowGeometry.ts` | **缺失文件**（流水线布局几何 hook） |

## 六、其他后端服务规模差（供后续逐项确认）

以下为 OT 明显多于独立版的服务文件（行数差，含测试组织差异，非全部等于功能缺）：
`route_proxy_service.rs` 24395 vs 22698、`route_config_service.rs` 4688 vs 4069、`config_write_service.rs` 1996 vs 1783、`direct_mode_auth.rs` 997 vs 632、`pii_model/runtime.rs` 430 vs 79、`pii_model/download.rs` 476 vs 249、`plugin_actions.rs` 229 vs 66、`plugin_contract.rs` 238 vs 51、`plugin_host.rs` 503 vs 203、`failure_rules.rs` 490 vs 85、`route_proxy_active_attempts.rs` 602 vs 296、`claude_model_picker.rs` 200 vs 139、`gemini_env.rs` 405 vs 93、`codex.rs` 653 vs 613。

其中 `failure_rules.rs`、`pii_model/runtime.rs`、`route_proxy_active_attempts.rs`、`gemini_env.rs`、`plugin_contract.rs`/`plugin_actions.rs` 的差距对应真实能力（失败规则判定、PII ONNX 运行时、活跃请求统计、Gemini 环境写入、effect 白名单），非纯测试。

## 七、建议优先级

1. **P0（用户点名）**：账号详情浮层（模型映射/请求统计）、直连多目标选择 UI + 服务层 `targets()`/`enable_for_home_target()`。
2. **P1**：OAuth adapter（cli/gemini/terminal + gemini/grok）、授权地址白名单、本机凭证读取。
3. **P1**：24 个内置 JS 脚本移植 + builtin plugin 命令注册。
4. **P2**：流量页 live/replay 切换（需适配目标版数据源）、InsightsScreen/GatewayScreen、设置页 insights 入口。
5. **P2**：逐项确认第六节服务差，补齐 `failure_rules`/`pii_model runtime`/`plugin_contract` 等真实能力。

## 八、后续补齐记录（2026-12-02）

按 P0→P2 顺序补齐，均已本地验证（typecheck 0 / test:run 1329 / build 0 / rust:check 0 / rust:test 2479 / diff-check 0）：

- **P0 账号详情浮层（已补）**：新增 `StatsDetailsPopover.tsx`（移植 OT 的通用 portal 浮层，避免与目标版同名额度组件冲突），在账号行接入「模型映射详情」（完整映射列表）与「请求统计详情」（请求/成功率/耗时/并发）；保留目标版原有统计文本。AccountsScreen 测试 330/330。
- **P0 直连多目标（已补）**：`DirectModeDialog` 升级为 OT 多目标版；后端 `DirectModeService::enable_for_target()` / `enable_for_home_target()` 支持按目标客户端写入并用 `targets_for`/`validate_target` 校验；`enable_client_direct_mode` 接受可选 `client_key`/`platform`；账号页接入 `getClientDirectTargets` 查询、加载态、错误重试与目标选择。直连测试已更新为新行为。
- **P1 内置脚本（部分完成）**：24 个脚本 + `sdk.js` + `manifest.json` + `failure-rules.json` 已复制到 `builtin_plugins/scripts/`，`embedded_sources()` 由 3 个桩改为 26 个真实脚本。**残余**：OT 脚本协议（`policy()` / `globalThis.host` / command 返回）与目标版 QuickJS 宿主（`handle(event,config,host)` / event 返回）不兼容，脚本尚未真正接入执行链；目标版 Rust 中间件链仍承担实际逻辑。
- **P1 OAuth adapter（未补，架构边界）**：OT 的 `cli/gemini/terminal.rs` 与 `gemini_oauth.rs`/`grok_oauth.rs` 会真实启动 CLI/OAuth 进程并读取本机凭据，目标版刻意采用「纯数据启动计划」安全模型（见前序 Ruling）。移植会改变安全边界，故保留 `providers.rs` 计划层，未引入进程执行。授权地址白名单/本机凭证读取因此也未接入。
- **P2 Insights（已补）**：`InsightsScreen.tsx` 移植并在 App.tsx 注册 "Insights" 屏幕、AppLayout 侧栏加入口（`nav.insights` i18n 已存在）。
- **P2 残余**：`GatewayScreen`（网关状态页，需导航重构）、流量页 live/replay 切换（目标版流量重放数据源与 OT 不同，无法整文件替换）——均保留目标版实现，未强行接入。

结论：用户点名的「账号编辑浮层」「直连多目标」已补齐；脚本资源已就位但协议未对接；OAuth 真实 adapter 与 Gateway/replay 因架构/安全边界保留为已知缺口。本次改动未提交、未发布。
