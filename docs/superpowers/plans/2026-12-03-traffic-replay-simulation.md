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


## PII / live 费用补齐修订（2026-12-04）

本计划上文的“已完成”仅记录前序已实现范围，不意味着可把 PII 原生推理和 live charge 缺失当作永久能力边界。两项已继续实际移植，绑定 `2026-12-04-pii-live-charge-completion.md`；实现、独立只读审查和最新全量验证以 `../../validation/2026-12-04-pii-live-charge-completion.md` 为准。旧测试数及旧源码快照不再作为当前工作区全部功能完成的证据，真实账号/生产模型质量等人工验收仍明确列出。
