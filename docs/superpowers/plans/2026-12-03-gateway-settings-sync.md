# Gateway 与 Settings 对标同步实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 将 OT 的 Gateway 状态页和设置页整体行为同步到独立版，并重新挂回独立版/SaaS 专属设置与页面，不丢失现有功能。

**Architecture:** OT `GatewayScreen`、`SettingsScreen`、`AppLayout` 是 UI 行为源；目标版现有 `client.ts` API、命令、设置持久化、SaaS/integrations 是数据和扩展底座。先迁移 Gateway，再按 tab/section 对齐 Settings；独立版功能作为显式扩展注册。

**Tech Stack:** React、TypeScript、TanStack Query、Vitest、现有 route-proxy APIs、Tauri。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 全局约束

- OT 基线：`d2133d9a308586bc6307f7402f4c35c707009fe6`；独立版目标与未提交改动保护见总计划。
- Gateway 页面优先复用目标版 `getRouteProxyStatus/getRouteProxyKey/routePoolTestModel/fetchRouteProxyModels/subscribeRouteProxyLiveLog`，只有 UI 确实需要且 OT 有的命令才新增 adapter。
- Settings 不能用 OT 文件整覆盖后删独立功能；逐 tab 对照，以 OT tab/字段为基线并保留目标版 SaaS、图片生成、MCP、Skills、Vibe、隐私审计、平台能力和账号池设置。
- SaaS 设置通过 `2026-12-03-saas-boundary-decoupling.md` 定义的扩展 prop 接入，不在通用设置控件中散落 adminCall。
- AppLayout 的 SaaS 插槽改动由 SaaS 子计划所有；本计划仅在其完成后接入 Gateway nav，并避免重叠编辑 SaaS 集成区。

## Review Focus

1. Route proxy offline/启动中/停止/错误状态都可读并有正确动作——测试 `gateway_status_controls_match_proxy_state`。
2. 复制 key、模型测试失败、日志字段为空/长 payload 不破版——扩展 GatewayScreen tests。
3. Settings 保存失败时保留 draft 与错误提示，不误报保存成功——扩展 `SettingsScreen.test.tsx`。
4. OT 新设置字段在旧配置缺失时有兼容默认值——测试 `settings_missing_optional_values_use_defaults`。
5. SaaS disabled 或 provider 查询失败不隐藏其他设置 sections——测试 `settings_extensions_are_independent`。

---

### Task 1:移植 Gateway 页面并接通既有 API

**Files:**
- Create/Replace: `src/screens/GatewayScreen.tsx`（以 OT 同路径为行为源）
- Modify: `src/lib/api/client.ts`（仅缺少的类型适配函数）
- Modify: `src/lib/api/types.ts`（仅 OT UI 实际需要且后端提供的字段）
- Create: `tests/GatewayScreen.test.tsx`

**接口：** `GatewayScreen` 直接消费目标版 route-proxy API；保持平台默认 `codex`，所有命令经 `lib/api/client.ts`，不在组件中直接调用 Tauri transport。

- [x] 从 OT `GatewayScreen.test.tsx` 梳理测试行为并迁移可用 fixture；先加目标页测试：状态、start/stop、API key copy、模型 test、live log/detail、加载和错误，确认 RED。
- [x] 移植 OT GatewayScreen 页面结构/交互，与现有 target DTO 对齐；为空的 optional field 显示 `—`，不构造假值。
- [x] 运行 `pnpm exec vitest run tests/GatewayScreen.test.tsx` 并确认 GREEN。

### Task 2:把 Gateway 注册到独立版路由和导航

**Files:**
- Modify: `src/App.tsx`
- Modify: `src/components/layout/AppLayout.tsx`
- Modify: `src/lib/i18n.tsx`
- Create: `tests/AppLayout.test.tsx`（如 SaaS 子计划已创建则扩展该文件）
- Test: `tests/GatewayScreen.test.tsx`

- [x] 写导航/路由测试：点击 Gateway 项呈现 GatewayScreen、active 状态正确、Traffic 的返回路径不变；确认 RED。
- [x] 将 `Gateway` 加入 `implementedScreens`、render branch 和导航入口；保留目标版所有既有导航及 feature visibility。
- [x] 补齐中英文 `nav.gateway` 文案，验证 narrow/collapsed layout 下入口名称和 aria label。
- [x] 运行 App/Layout/Gateway tests 与 `pnpm typecheck`。

### Task 3:Settings 以 OT tabs/fields 为基线对齐

**Files:**
- Modify: `src/screens/SettingsScreen.tsx`
- Modify: `src/lib/api/types.ts`
- Modify: `src/lib/api/client.ts`
- Modify: settings components under `src/components/settings/**`
- Modify: `tests/SettingsScreen.test.tsx`

**接口：** Settings 页面仍通过 `getSettings/saveSettings` 与现有 `AppSettingsView` 通信。对每个 OT 字段：若目标版 `AppSettingsView` 已有对应字段则映射其现有字段；否则先确认 target Rust settings struct/command 支持后再扩展，禁止只加 UI 假开关。

- [x] 从 OT `SettingsScreen.tsx` 与 target `SettingsScreen.tsx` 生成逐 tab/字段清单，在测试中先覆盖缺失的用户可见行为；确认新增测试 RED。
- [x] 按 `general/agents/privacy/network/notifications/proxy/data/logs/plugins` 等 OT sections 对齐 tabs、字段、默认值、保存/重置/错误状态。
- [x] 每个新增 native setting 先增加 Rust serde/default/persistence 测试，再接前端 UI；没有独立版对应后端能力时不得展示失效开关。
- [x] 运行 SettingsScreen 和相关组件测试、`pnpm typecheck`。

### Task 4:重新挂回独立版与 SaaS settings extensions

**Files:**
- Modify: `src/screens/SettingsScreen.tsx`
- Modify: `src/components/settings/plugin-management-settings.tsx`
- Modify: `src/components/settings/PluginsSettings.tsx`
- Modify: `src/App.tsx`
- Modify: `tests/SettingsScreen.test.tsx`

- [x] 建立清单并为每项加存在性测试：SaaS settings extension、图片生成开关、MCP/Skills 管理、Vibe/terminal 配置、隐私遮罩/审计、route-proxy HTTPS、tailscale/web-service/notifications 等现有独立版设置。
- [x] 将 OT Settings shell 与现有独立组件组合，确保独立 feature 内容保留但不混入 OT 核心设置组件；SaaS 按 SaaS 子计划组件插槽挂接。
- [x] 增加回归断言：OT 设置 tab 可访问且独立版扩展入口仍可打开；SaaS 查询错误不阻塞通用设置。
- [x] 运行完整设置测试集与 `pnpm typecheck`。

### Task 5:Gateway/Settings 视觉和全量验证

**Files:**
- Modify: Gateway/Settings tests as needed

- [x] 用组件测试覆盖 narrow viewport、collapsed sidebar、loading/error/empty state 与 dialogs 的关闭/键盘行为。
- [x] 运行 `pnpm exec vitest run tests/GatewayScreen.test.tsx tests/SettingsScreen.test.tsx tests/PluginsSettings.test.tsx tests/AppLayout.test.tsx`。
- [x] 运行 `pnpm typecheck`、`pnpm build`、`git diff --check`；SaaS 相关测试一并运行，确认导航/扩展无回退。


## 续接实施记录（2026-12-04）

Gateway与单viewer生命周期、OT九tabs、独立/SaaS扩展及默认模型write/stale已实施。Tasks 1–4 已按现有 RED/GREEN 证据核对，不重做已完成操作；Task 5 的最终跨模块验证已全部通过，详细结果见最终验收表。

本批完整字段/功能保留清单、作者复核、裁定与人工验收边界见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交/推送/升版本；保留 `.superpowers/sdd/` 证据与原有 `.zcode/`。

### 最终验收（2026-12-04）

本计划 Tasks 1–5 完成：Gateway、单viewer订阅生命周期、OT九tabs、独立/SaaS扩展、全局JSON规则/长会话、真实模型枚举与默认模型write/stale均接通。作者复核修复详情焦点/键盘和multipart音频被全局规则误挡两项。PII保留真实模型管理，但未声明目标已具备原生模型推理；非JSON文件不作为文本扫描。

- 前端最终：135 文件 / 1426 passed；Gateway/订阅/导航 30 passed；设置/插件/SaaS 边界 53 passed。
- Rust 最终：2613 passed / 15 ignored / 0 failed；main/doc-tests通过。15 ignored中2项为由父测试显式运行的fixture child，其余13项是既有人工/外部资源测试。
- 最终 typecheck/build/rust:check/server:check、发布manifest 64/64、定向rustfmt及git diff --check通过；70个产品/测试文件与最终源码快照一致。
- 最终是作者自审，未委派独立reviewer；保留明确能力边界与未实测项，详见 `docs/validation/2026-12-04-remaining-otools-sync.md`。未提交、推送、改版本或tag。


## PII / live 费用补齐修订（2026-12-04）

本计划上文的“已完成”仅记录前序已实现范围，不意味着可把 PII 原生推理和 live charge 缺失当作永久能力边界。两项已继续实际移植，绑定 `2026-12-04-pii-live-charge-completion.md`；实现、独立只读审查和最新全量验证以 `../../validation/2026-12-04-pii-live-charge-completion.md` 为准。旧测试数及旧源码快照不再作为当前工作区全部功能完成的证据，真实账号/生产模型质量等人工验收仍明确列出。
