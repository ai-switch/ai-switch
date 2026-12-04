# SaaS 边界解耦实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** 将 SaaS 状态、导航和设置入口从独立版通用 App/Layout/设置组件中抽离，同时保持 SaaS 管理与用户功能原样可用。

**Architecture:** `src/saas` 提供窄的 feature-state、导航项和设置扩展组件；通用 shell 只接收 React 节点扩展，不认识 SaaS API。SaaS API、计费和服务端实现继续留在 SaaS 模块，不建设通用插件框架。

**Tech Stack:** React、TypeScript、TanStack Query、Vitest、现有 Tauri/Web transport。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 全局约束

- 源/目标基线见 `docs/superpowers/plans/2026-12-03-otools-sync-master-plan.md`。
- 保留 `src/saas/**`、`src-tauri/src/saas/**` 的现有业务行为、API、路由和数据；只整理前端集成边界。
- SaaS 关闭、状态查询失败或服务端不可用不得阻断 App 启动、通用设置和核心导航。
- 不创建通用 extension registry、依赖注入容器或新的运行时插件系统。
- 不改 SaaS 数据模型/迁移，不触碰当前工作区中与本计划无关的脏文件。

## Review Focus

1. `config.get` 失败时不得误隐藏核心功能或显示未捕获错误——测试 `saas_feature_state_failure_is_non_blocking`。
2. SaaS 关闭时导航/设置入口隐藏，但手工导航到 SaaS 页时行为明确——测试 `saas_disabled_navigation_is_hidden`。
3. SaaS 启用状态切换后导航可刷新，不需要重载 App——测试 `saas_config_refresh_updates_feature_state`。
4. SaaS 设置扩展被卸载或加载失败时通用插件/图片生成设置仍可用——测试 `plugin_management_renders_without_saas_extension`。
5. SaaS 请求不能泄漏 CSRF/session 到通用 API 或改变核心请求 transport——扩展现有 SaaS API 测试。

---

### Task 1:建立 SaaS feature-state 边界

**Files:**
- Create: `src/saas/integration.tsx`
- Modify: `src/saas/index.ts`
- Modify: `src/App.tsx`
- Test: `tests/SaasIntegration.test.tsx`

**接口：** `SaasFeatureProvider({children})` 提供 `enabled` 与 `refresh()`；`useSaasFeature()` 返回 `{ enabled: boolean, refresh: () => Promise<void> }`。配置读取仍由 SaaS 模块内部的 `getSaasConfig()` 调用 `adminCall("config.get")`。加载失败返回 `enabled:false`，错误不冒泡到 App root。

- [x] 先写 provider 测试：初始加载、配置启停刷新、API 失败回退；运行 `pnpm exec vitest run tests/SaasIntegration.test.tsx` 确认 RED。
- [x] 实现 provider/hook，将 `adminCall` 与 `config.get` 从 `App.tsx` 移入 `src/saas/integration.tsx`。
- [x] 将 App 的主体拆为 provider 内可消费 hook 的子组件；保留已有屏幕导航、深链和 SaaS 管理页行为。
- [x] 重跑该测试，确认 GREEN，并运行 `pnpm typecheck`。

### Task 2:以插槽接入 SaaS 导航

**Files:**
- Create: `src/saas/NavigationItem.tsx`
- Modify: `src/components/layout/AppLayout.tsx`
- Modify: `src/App.tsx`
- Test: `tests/SaasNavigation.test.tsx`

**接口：** `AppLayoutProps` 增加 `systemNavigation?: (collapsed: boolean) => ReactNode`，在通用系统导航项之后渲染；由 Layout 传入响应式实际折叠状态，App 提供 `SaasNavigationItem`。该导航项消费 SaaS feature-state 并在启用时提供进入 `SaaS` 的入口。

- [x] 写布局测试：无插槽、插槽渲染、当前屏幕状态传递；确认 RED。
- [x] 删除 `AppLayout` 中 `saasEnabled`、SaaS 文案/图标/条件分支，改为渲染 `systemNavigation`。
- [x] 把当前 SaaS 导航项移至 SaaS 模块，App 仅负责提供 active/onNavigate 参数。
- [x] 运行 `pnpm exec vitest run tests/SaasNavigation.test.tsx tests/SaasIntegration.test.tsx` 与 `pnpm typecheck`。

### Task 3:把 SaaS 设置作为独立扩展

**Files:**
- Create: `src/saas/SaasSettingsExtension.tsx`
- Modify: `src/saas/index.ts`
- Modify: `src/screens/SettingsScreen.tsx`
- Modify: `src/components/settings/plugin-management-settings.tsx`
- Test: `tests/SaasSettingsExtension.test.tsx`
- Test: `tests/SettingsScreen.test.tsx`

**接口：** `PluginManagementSettings` 接受可选 `saasSettings?: ReactNode`，仅负责放置扩展内容；`SettingsScreen` 将它透传；App 提供 `<SaasSettingsExtension onConfigChanged={refresh} />`。扩展内部封装 `SaasPluginSwitch` 与 `SaasLocaleProvider`。独立版图片生成开关和通用插件管理不再依赖 SaaS 模块。

- [x] 写设置扩展测试：传入时显示 SaaS 控件，不传入时插件管理/图片生成控件仍显示；确认 RED。
- [x] 移除 `plugin-management-settings.tsx` 对 `../../saas` 和 `../../saas/i18n` 的直接依赖。
- [x] 在 SaaS 模块实现独立扩展组件，并沿 `SettingsScreen` 的扩展 prop 接入。
- [x] 扩展现有 SettingsScreen 测试验证 SaaS callback 生效且 SaaS 查询失败不影响其他设置。
- [x] 运行 `pnpm exec vitest run tests/SaasSettingsExtension.test.tsx tests/SettingsScreen.test.tsx tests/PluginsSettings.test.tsx` 和 `pnpm typecheck`。

### Task 4:验证 SaaS 模块边界与独立能力

**Files:**
- Modify: `tests/PluginBoundaries.test.tsx`
- Modify: `tests/SaasIntegration.test.tsx`
- Modify: `tests/SaasSettingsExtension.test.tsx`

- [x] 增加边界断言：通用 Layout 不导入 `src/saas`，通用 PluginManagementSettings 不导入 SaaS API/i18n；SaaS 集成只发生在 App composition 和显式扩展组件。
- [x] 验证 SaaS API error/401/disabled 场景现有行为不变；确认测试 RED 后按需要修正边界，不改 SaaS 业务协议。
- [x] 运行相关 Vitest、`pnpm typecheck`、`pnpm build`、`git diff --check`。



