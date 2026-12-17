# Traffic、Replay 与模拟器同步实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 以 OT TrafficScreen 的 live/replay/simulation 三模式和交互为基线同步独立版流量页；真实回放独立版 usage/proxy 数据，不伪造不存在的字段或费用。

**Architecture:** OT `TrafficScreen.tsx`、`trafficReplay.ts`、CSS 和相关 UI tests 作为页面/调度行为源；独立版现有 route-proxy live activity、account pool 与 usage replay API 作为数据源。用 `trafficReplayAdapter.ts` 将 target cursor/event DTO 适配到页面模型，保持后端分页语义，不复制 OT 页面实现两套。

**Tech Stack:** React、TypeScript、TanStack Query、Vitest、Rust、SQLite。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 全局约束

- 功能源 OT：`d2133d9a308586bc6307f7402f4c35c707009fe6`；目标基线/脏工作区保护见总计划。
- 页面基准采用 OT TrafficScreen/replay/simulation 的完整用户交互；独立版已存在的 live activity、账户余额和模拟器行为必须保留或并入 OT 页面，不可因复制覆盖而丢失。
- Target replay 数据来自 `getTrafficReplayEvents`/`usage_events`，cursor 字段为 `occurred_at`，事件字段目前仅保证 id/time/credential/model/amount/price source；不可假造 platform/client/success/duration/上游请求日志信息。
- 没有实际价格或币种时显示未记录；未知币种不强制归 USD/CNY；simulation 的虚拟余额/声音不写入真实账单。
- 保持分页上限和重复 cursor 防护、取消 generation 语义、组件卸载清理 interval/audio。

## Review Focus

1. `since >= until` 或非法本地日期不发请求并显示验证错误——测试 `traffic_replay_rejects_invalid_range`。
2. 分页 cursor 重复/取消时不无限循环且不展示部分过期数据——扩展 `otoolsTrafficReplay.test.ts`。
3. target replay 无账户名、无 price source 或未知 currency 时使用历史/未知标签而不伪造数值——测试 `replay_adapter_preserves_unknown_metadata`。
4. 从 replay 切回 live 或开启 simulation 时旧 timer/animation/audio 不继续运行——扩展 `TrafficScreen.test.tsx` 与音频 hook tests。
5. 新 OT 回放 UI 不改变目标版 active proxy event 订阅和 route-proxy live flow——测试 live path regression。

---

### Task 1:建立 OT 回放行为与目标 DTO adapter 测试

**Files:**
- Create: `src/lib/trafficReplayAdapter.ts`
- Create: `tests/trafficReplayAdapter.test.ts`
- Modify: `src/lib/trafficReplay.ts`
- Modify: `src/lib/api/types.ts`

**接口：** `toOtReplayEvent(event: TrafficReplayEvent): ReplayDisplayEvent` 将 target usage replay DTO 映射为页面所需的最小 event：id、时间、credential/account identity、model、optional recorded charge、optional fields。缺失信息保留为 `null`，不得伪装成 OT request-log 事实。

- [x] 先写 adapter tests：已知映射、空 credential、未知价格/币种、非正数/非安全整数金额；确认 RED。
- [x] 对照 OT `trafficReplay.ts` 明确 target helper 返回类型；把原有 `getRecordedCharge` 返回数字改为保留货币的明确金额类型（若调用方现有 UI依赖数字，先做定向兼容测试）。
- [x] 实现 adapter 和稳定的账户/客户端历史标识，避免相同凭据事件生成重复节点。
- [x] 运行 `pnpm exec vitest run tests/trafficReplayAdapter.test.ts tests/otoolsTrafficReplay.test.ts` 确认 GREEN。

### Task 2:同步 replay loader、cursor 和播放调度

**Files:**
- Modify: `src/lib/trafficReplay.ts`
- Modify: `src/lib/api/client.ts`
- Modify: `src/lib/api/types.ts`
- Modify: `tests/otoolsTrafficReplay.test.ts`

- [x] 先加 target cursor `occurred_at/id` 翻页、重复 cursor、取消、排序、speed 0.5/1/2/4、最大 delay 限制测试；确认 RED。
- [x] 以 OT 行为同步 `loadTrafficReplayEvents`/schedule；保留 target 的 cursor wire shape，不把 OT `created_at` 强塞进 API 类型。
- [x] 验证查询范围以 RFC3339 UTC 发给现有 API，历史页面不发 upstream request、不更新 route account balances。
- [x] 运行 replay helper tests 与 target Rust `traffic_replay` 定向测试（`CARGO_TARGET_DIR=target-codex`）。

### Task 3:以 OT 页面整体行为覆盖/移植 TrafficScreen

**Files:**
- Modify: `src/screens/TrafficScreen.tsx`
- Modify: `src/screens/TrafficScreen.css`
- Modify: `src/components/traffic/**`（仅页面需要变化的组件）
- Modify: `src/lib/useTrafficActivity.ts`
- Modify: `tests/TrafficScreen.test.tsx`
- Modify: `tests/TrafficDialog.test.tsx`

- [x] 从 OT `TrafficScreen.test.tsx` 移植 mode、date range、loading/progress/error、play/pause/stop/speed、replay filtering/selection 与 simulation 测试；对与 target API 不同处使用 adapter fixtures；先确认相关新测试 RED。
- [x] 以 OT Screen 为页面交互基线，接 `getTrafficReplayEvents` 和 adapter；保持 target route-proxy activity hook、账户池 catalog、balance badges、error details 和 onBack 行为。
- [x] 同时提供 live/replay/simulation 切换；simulation 只在 live 模式运行，与 replay 互斥；模式切换清理上一模式 timer/selection/charge animation。
- [x] 对 replay 不存在的客户端、平台、成功状态、耗时或金额显示 `Unknown/未记录`，不渲染伪造动画费用。
- [x] 运行 `pnpm exec vitest run tests/TrafficScreen.test.tsx tests/TrafficDialog.test.tsx tests/TrafficSimulationPacket.test.tsx tests/TrafficSimulationSoundControls.test.tsx` 确认 GREEN。

### Task 4:对齐模拟器与生命周期清理

**Files:**
- Modify: `src/lib/trafficSimulation.ts`
- Modify: `src/lib/useTrafficSimulation.ts`
- Modify: `src/lib/useTrafficSimulationAudio.ts`
- Modify: `src/components/traffic/TrafficSimulationSettings.tsx`
- Modify: `tests/TrafficScreen.test.tsx`
- Modify: `tests/useTrafficSimulationAudio.test.tsx`

- [x] 把 OT simulation test cases 移植到 target，覆盖创建/重置余额、动态 rate、并发节点、随机事件、start/stop 与 replay 模式互斥；确认缺失行为 RED。
- [x] 以 OT 参数和控制体验为准同步 simulator；保留 target 的余额 badge/account summary 展示和已有声音 controls，模拟流水不落数据库。
- [x] 添加卸载、document hidden、切换模式、停止运行时 timer/audio/generation 全部失效的测试。
- [x] 运行 simulation/audio tests 确认 GREEN。

### Task 5:页面 API / Rust 回放契约回归

**Files:**
- Modify: `src-tauri/src/core/traffic_replay.rs`（仅如分页/时间语义需修复）
- Modify: `src-tauri/src/database/repositories/route_pool_repository.rs`（仅如 query contract 需修复）
- Modify: `src-tauri/src/commands/b2_commands.rs`（仅如必要）
- Modify: `src-tauri/src/core/traffic_replay.rs` tests

- [x] 为 replay API 加稳定排序、边界窗口、游标分页不重复/不丢失、limit clamp、offset 时区归一测试。
- [x] 只有测试证明 OT 页面必需且源 usage metadata 实际存在时才新增可选 API 字段；不在缺数据时把 proxy live logs 与 usage charge 混为一条账单记录。
- [x] 运行全套 Traffic Vitest、`pnpm typecheck`、`pnpm build`、`$env:CARGO_TARGET_DIR='target-codex'; pnpm rust:check`、`pnpm rust:test` 和 `git diff --check`。


## 续接实施记录（2026-12-04）

usage adapter、live/replay/模拟器、控制/取消/hidden清理与分页时间语义已实施。Tasks 1–4 已按现有 RED/GREEN 证据核对，不重做已完成操作；Task 5 的最终跨模块验证已全部通过，详细结果见最终验收表。

本批完整字段/功能保留清单、作者复核、裁定与人工验收边界见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交/推送/升版本；保留 `.superpowers/sdd/` 证据与原有 `.zcode/`。

### 最终验收（2026-12-04）

本计划 Tasks 1–5 完成：usage adapter、回放控制/UTC范围/分页、unknown事实与明确币种、模拟器余额/声音及hidden清理均已接通。offset与亚毫秒/临秒边界、稳定分页回归GREEN。live没有真实charge时不伪造费用；派生UTC排序键的超大库性能未实测。

- 前端最终：135 文件 / 1426 passed；Gateway/订阅/导航 30 passed；设置/插件/SaaS 边界 53 passed。
- Rust 最终：2613 passed / 15 ignored / 0 failed；main/doc-tests通过。15 ignored中2项为由父测试显式运行的fixture child，其余13项是既有人工/外部资源测试。
- 最终 typecheck/build/rust:check/server:check、发布manifest 64/64、定向rustfmt及git diff --check通过；70个产品/测试文件与最终源码快照一致。
- 最终是作者自审，未委派独立reviewer；保留明确能力边界与未实测项，详见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交、推送、改版本或tag。


## 插件当前工作树基准补齐（2026-12-12）

用户确认请求日志和历史回放也以插件版当前工作树为行为基准，不应以“待对照”结束。独立版对接继续使用自身 Tauri/Web API，但已有历史请求元数据应按插件 DTO 完整映射；字段缺失时保持未记录，不从当前账号目录补造客户端/平台/成功/耗时。读取仍只读，不发送上游请求或修改余额；独立版自定义时间范围、取消/隐藏清理与模拟器控制保留。

- [x] 请求日志桌面表格采用插件版最新同级 grid 布局及表头/行对齐，保留独立版自定义时间范围和分页。
- [x] 回放 API 以插件 DTO 投影历史 platform、client、account label、success、attempt、duration、requested/upstream model 和 USD/CNY 价格；游标改用 created_at，保持 RFC3339 精度、半开时间窗、稳定完整分页。
- [x] Replay helper 与节点/详情显示按实际历史字段构建；无账号 ID 时按事件 ID 隔离未知事件，不从当前客户端/账号目录推断历史记录事实。
- [x] 按插件显示活动账号的上游模型及计数；补齐 helper、Rust 和 UI RED→GREEN 回归。
- [x] 验证后将 request-log/traffic/traffic-styles 从 pending 重新分类为已对照的 host-adapter（或共享项），附契约测试；两仓 pair check 不再报告这三项待处理。


### 插件基准补齐验收（2026-12-12）

- 请求日志、回放字段适配、活动上游模型/计数和回放详情的定向前端测试：5 个文件 / 91 项通过；`pnpm typecheck` 通过。
- Rust 回放定向测试：9 项通过；查询已移除无用的当前账号目录连接，历史平台和账号标签只读取事件快照 metadata。
- `pnpm shared-core:test`：44 项通过；两仓配对检查为 `pair-ok`，request-log/traffic/traffic-styles 已从 pending 改为 host-adapter。其余 9 项仍待核对项不属于本次完成范围。
- `git diff --check` 通过。未提交、未推送、未改版本或 tag。


## 供应商账号池剩余对标（2026-12-12）

以插件版 `CodexChannelsScreen` 和 `AccountsScreen` 为共同功能基准，采用按交互/业务场景的逐项合并，不整体覆盖独立版账号页。普通账号分组两端都有，按插件交互对齐；仅保留独立版旧 Claude 三组的兼容浏览、多组选区导出/确认清理以及 SaaS 与宿主路由回调，不把通用旧 UI 当作独有能力保留。

- [x] 将多模态选择控件并入供应商账号页工具栏并采用插件版紧凑筛选样式；保留 independent-only 流量入口及深链/聚焦回调。
- [x] 对照两端账号工具栏、卡片、分组及路由操作的实际行为/回归用例；共享功能已对齐，独立版宿主/旧 Claude 多组能力保留。
- [x] 同步两端共享清单分类并完成账号页定向验证、typecheck 与 pair check。

### 账号池对标收尾（2026-12-15）

- Claude 角色表、`claude-roles.ts` 与账号预设文件的配对哈希一致；映射编辑器代码区块一致，六个 Claude 请求槽位均有可选 1M 声明。
- 动态分组及路由优先级在两端均有回归；独立版继续保留旧 Claude 分组备份/多组管理、SaaS 和宿主路由回调。未发现需改动的账号页生产代码。
- 新增 fallback 槽位 `supports_1m` 保存与六个槽位 1M 控件覆盖；`accounts-one-m-fallback-red.log` 预期失败，`accounts-one-m-fallback-green.log` 30 passed / 351 skipped；两端既有定向回归独立版 51 passed、OT 版 41 passed。
- 双仓共享契约分类为 118 shared / 56 host adapters / 7 pending。

### 供应商账号池进展（2026-12-13）

- 已完成紧凑模态/供应商/批次工具栏，筛选和列表操作固定在列表滚动区外，批次支持多选、清空、Esc 和焦点恢复。
- 已接入插件统一统计条：模型数/完整映射浮层、成功率/请求明细/最近与平均耗时、并发编辑、输出 tok/s；移除已被替代的旧模型行和三个显示开关，避免旧偏好隐藏新统计条或产生嵌套按钮。
- 已同步 provider 额度窗口、缺失/不支持提示，区分各窗口重置时间和额度刷新时间；officialQuota helper 两端按共享文件管理。
- 已发现并修复独立版 TPS 端到端单位错误：字段 recent_tps_milli 为 tok/s ×1000，SQL 不能只返回 tok/s；插件源当前仍有同样的单位错误，未擅自改动其业务代码。
- 供应商外壳已逐项对照，剩余差异为宿主回调；AccountsScreen 仍 pending，后续继续通用模型映射、Claude 槽位、预设和中转余额等场景。
- OAuth 已拆为独立页签，与批量 JSON 维持独立草稿；按供应商按钮发起授权，成功自动追加至可审阅列表，只有点击保存才入库。授权进行中或有未追加结果时禁用切页与保存；错误 JSON 不覆盖，修正后可重试追加。桌面授权/Web 限制沿用独立版 staged API。
- JSON/OAuth 文本、JSON 文件的批次名称改为选填：不填时不创建批次；后端账号服务定向回归 55 项通过。
- 可选批次阶段前端全量 150 文件 / 1559 passed，typecheck/build 通过；两端 pair-ok（79 shared / 36 adapter / 8 pending）。可选批次改动后，AI 通道 Rust 全量 2752 passed / 20 ignored，main 与 doc-tests 通过。
- API 创建页改为基础 → 请求处理 → 高级；编辑页移除重复的故障处理页签和独立 User-Agent 表单，改由请求头插件、响应与异常、模型状态和自动恢复统一管理。移除旧容量类快捷预设，重试参数统一在处理链编辑。
- 已对照 OT 当前的 `resolvePipeline`、`writePipelineToConfig`、原生模型测试和健康策略路径：兼容旧配置读取，不等于持续写回旧值。只有历史记录携带的 `failure_policy` 原样保留，编辑只写 `pipeline`，不新增或刷新 `failure_policy`。旧请求头迁入请求头插件后移除 `headers`。模型测试走生效策略，账号异常与冷却走健康动作，不因旧值恢复已删除、禁用或透传的插件。

## PII / live 费用补齐修订（2026-12-04）

本计划上文的“已完成”仅记录前序已实现范围，不意味着可把 PII 原生推理和 live charge 缺失当作永久能力边界。两项已继续实际移植，绑定 `2026-12-04-pii-live-charge-completion.md`；实现、独立只读审查和最新全量验证以 `../../validation/2026-12-04-pii-live-charge-completion.md` 为准。旧测试数及旧源码快照不再作为当前工作区全部功能完成的证据，真实账号/生产模型质量等人工验收仍明确列出。

## 逐账号供应商插件续接（2026-12-15）

用户已将供应商注册纳入共同功能。基准为 OT 当前工作树及已提交的 a8af06e；不移植 OT 宿主、未接通的接口或并行开发中的无关功能。对照其逐账号设计与验证记录。保留独立版桌面与 Web、SQLite、现有 V1 数据包和统一账号池适配，不维护两种供应商配置。

- [x] 先收取 `plugin_migration_` 三个 RED，修正 `plugin_center/migration.rs` 与 `plugin_middleware.rs` 的策略、透传和 URL 迁移，验证三项通过。
- [x] `models/account_provider.rs`、`services/provider_registry.rs`、`plugin_service.rs`：用 OT 示例测试目录、冲突、禁用与重新安装，V2 限本地、显式启用、授权与包指纹绑定，保留 V1 保护。
- [x] `provider_account.rs`、`provider_tasks.rs`、`route_credential_repository.rs` 与插件命令：验证逐账号预览和乐观并发检查、任务授权/撤销、受控回调、余额驱动，适配独立版处理链与桌面/Web 命令。
- [x] `PluginsScreen`、`AccountsScreen`、插件设置与 API：先导入 OT 目录/模板/授权回归，接入供应商选择、过滤、模板审阅和任务页，保留独立宿主入口。检查命令契约和示例文档。
- [x] 运行 typecheck、前端测试/构建、AI 通道桌面及 Server 检查和 Rust 测试、共享清单与差异检查；记录实测结果和未完成边界。不提交、推送或发版。

### 本轮验收（2026-12-15）

- 续接时 OT 已到 `e223bf0`，核对本轮逐账号代码仍以 `a8af06e` 为准。未同步与本轮无关的后续变更。两端只共享实际相同的源码、脚本与示例；独立版安装目录、桌面命令、Web 权限和数据库仍由宿主适配。
- 修复了 V2 升级时旧实例继承新默认值、脚本初始化阶段的宿主调用，以及新 API 账号没有完整处理链导致模板审阅后编辑失败的问题。新实例采用目录默认值，旧实例只读取已存配置。验证覆盖星驰预设、两账号隔离、模板升级、重新安装和授权失效。
- `pnpm typecheck`、`pnpm build`、桌面 `pnpm rust:check` 和 `pnpm server:check` 通过。前端全量 155 文件 / 1665 passed；AI 通道 `pnpm rust:test` 2875 passed / 19 ignored，main 和 doc-tests 通过。中间件文档 4 项、供应商示例 11 项、共享检查脚本 44 项通过。双向 `shared-core:pair` 通过（118 shared / 54 host adapters / 9 pending）。
- [中间件说明](../../plugins/middleware.md)与 [Provider API](../../plugins/provider-api.md)已按独立版入口和脚本能力修订。验证使用临时库和固定响应，未用真实供应商凭据或执行收费请求。未实测真实桌面安装对话框；普通中间件的完整 `onComplete`、通用状态与动作不计作本轮已完成项。未提交、推送或发版。

## 普通中间件的账号收尾事件（2026-12-15）

延续既定 OT-first 设计，核对 `e223bf0` 的 `plugin_actions`、`plugin_host`、`route_proxy_service` 及中间件契约，仅续接上轮的 `pending/plugin-middleware`。使用现有 SQLite 状态与回执表、已验证的内存脚本绑定及独立版按实际尝试计费的流式收尾，不新增第二套运行时或改动供应商授权流程。

- [x] `route_proxy_service/plugin_account_event_tests.rs`：用本地上游、临时目录和真实账号链先记录 RED，再验证成功、重试、失败续写候选、流结束、旧绑定和服务世代失效。
- [x] `plugin_actions`、`plugin_host`、`plugin_service/runtime`：补权限投影、32 项整批校验、即时包绑定、账号/插件私有状态、事务去重、并发组合、暂停/撤销/归档保护和 4096 条有界回执；确保供应商任务回执不被清理。
- [x] `route_proxy_service` 和 `attempt_accounting`：按实际上游尝试、在原有健康/计费结算之后派发；流内换号的失败在切换前结算；SaaS 隔离不提交本地动作，客户端追踪头不作 ID，状态变更才通知，插件错误不改上游响应。
- [x] 更新独立版文档及双仓共享清单；运行 AI 通道桌面/Server 检查、Rust 全量、定向与文档/配对验证。只在当前 main 修改，不提交或发版。


### 普通中间件账号收尾（2026-12-15）验收

- RED→GREEN：初始三个真实网关用例分别证明成功时缺少 `onComplete`、`state.read`/`state.write` 被错误拒绝。补事务失败/整批拒绝、SaaS 隔离、外部 trace 伪造、并发重复、实例停用/重装、归档保护、插件顺序、供应商任务回执留存，以及流式续写换号和拒绝候选用例。曾发现续写候选被拒绝时事件漏发，及 `attempt` 按轮次而非实际上游请求数编号，分别补回归后通过。
- 定向 Rust：`middleware-actions-targeted.log` 98 passed；中间件文档 5 passed；共享脚本 44 passed。
- 全量 AI 通道：`middleware-rust-check-final.log`、`middleware-server-check-final.log` 通过（项目既有 warnings）；`middleware-rust-test-final.log` 2889 passed / 19 ignored，main 与 doc-tests 通过。最终执行了本轮新增及相关模块 98 项回归。选定新增/改动核心文件 rustfmt check 和双仓 `git diff --check` 通过。
- 配对契约：将已完成的 `pending/plugin-middleware` 从 pending 改分 host-adapter，保留 OT 原生实现，不改 OT 业务代码；双向 `shared-core:pair` 最终 `pair-ok`（118 shared / 55 host adapters / 8 pending），共享哈希未漂移，独立版及 OT 两份基线证据均按各自 role/HEAD 保留。
- 无真实供应商授权或收费调用；未提交、推送、发版；未开始任何后续待办。

## 客户端接入清单对标（2026-12-16）

沿用用户已确认的 OT 基准和清单顺序，仅完成 `pending/client-setup`；不进入账号选择、网关、PII、会话或设置等后续项。页面流程以 OT 为基线；独立版另修复了所选客户端 key 到原生配置目标 key 的还原映射错误，因此该屏保留 host-adapter 分类。

- `src/lib/clientSetup.tsx`：按 OT 已落地实现使用描述符平台，发现 Codex、Claude、Gemini、Grok、OpenCode、OpenClaw、Hermes；Gemini 徽标与实际 generateContent 协议一致。后端适配器已经存在，不新增未实现客户端，也不从 UI 协议标记反推写入平台。
- `src/lib/api/client.ts`：写入/预览只在用户明确选择时传 `codexDefaultModel`；不选择时省略字段，与 OT 一致。不改变独立版 Tauri/Web 传输及配置文件写入边界。
- `tests/ClientSetupScreen.test.tsx`：以实际组件验证跨平台发现/恢复/持久化和分组写入、Codex 默认模型草稿、失效模型、非 Codex 组隔离、快照回滚及单客户端原生还原；新增测试夹具应返回 QueryClient，回滚结果保留完整 operation/snapshot/target 信息。
- `tests/routeProxyModelContract.test.ts`：对真实 API 包装器断言调用 payload，明确选择传值、不覆盖省略。两端契约清单补入实际共享的辅助模块，不用 host-adapter 隐藏共同功能缺失。

- [x] 页面已有 46 项及 API 显式模型用例通过；API 省略字段用例 RED（多出 null）→ GREEN（49 passed）。
- [x] 补跨客户端回归并定位辅助模块遗漏；修正测试夹具，不改产品来迎合夹具。
- [x] 跨平台列表与 Gemini 徽标均先 RED，精确同步 OT `clientSetup.tsx` 后 GREEN；OpenCode/OpenClaw/Hermes 复用已有后端描述符/适配器。
- [x] 定向 UI/API 回归 56 passed；typecheck、build、AI 通道配置服务测试 82 passed、shared-core 测试 44 passed、pair（119 shared / 57 host adapters / 6 pending）及 diff-check 通过。构建保留已有 OCRAD externalized/eval 警告；未运行真实客户端或改写真实用户配置。

## 凭据选择与历史分组对标（2026-12-16）

按清单处理 `pending/credential-selection`。核对后保留 `host-adapter`，不把独立版历史 Claude 备份视图和多组选区导出复制到 OT 插件：OT 当前是单组选择产品形态；共同导入/导出、schema version 1、条目校验、指纹/来源去重、用户显式恢复成员资格、未引用分组启动收敛均已有两端实现。

- 独立版 `group_ids` 仅属于只读分页/导出选择上下文，列表查询验证 `group_id` 与 `group_ids` 互斥并拒绝空数组；从独立版 API/AccountScreen 路径确认备份哨兵不会传给批量/组写接口。导出后端沿用已有凭据 ID，再按 selection context 进行平台、池范围和分组成员校验，全部 ID 不满足时不泄漏 JSON。
- 两端 `RouteCredentialTransfer` 原生结构、导入导出服务及基础 JSON schema 相同。OT 没有 `group_ids` 是有意的单组选区边界，不是漏同步；不把此字段加入插件，也不改 transfer schema version 1。
- 文件保存保留宿主 adapter：独立版 Web 用下载，独立桌面与 OT 使用各自原生 save dialog / native command。无需统一用户可见保存 UI。

- [x] standalone 账号页历史分组/导出/清理用例 6 passed；基础导出对话框与 transfer helper 17 passed。
- [x] standalone AI 通道 transfer Rust 72 passed；OT `AccountsScreen`、导出对话框/助手 289 passed；OT native transfer Rust 67 passed。
- [x] 双端共享清单将本项标为 host-adapter，保留证据测试引用；后续只剩真实安装数据库/数据升级场景不在本轮重复改写。
- [ ] 共享清单测试、双向 pair 与本轮目标路径 diff-check 最终复验。
