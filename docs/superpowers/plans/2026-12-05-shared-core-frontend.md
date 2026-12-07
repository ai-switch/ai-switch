# 前端贡献与宿主组合实施计划（A）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. 当前未选择执行方式；不因本段自动派发代理。

**Goal:** 两仓复用页面/导航/设置贡献与公共 shell，同时完整保留各自功能和宿主关闭协议。

**Architecture:** `src/app` 保存公共契约、renderer、核心导航状态和页面工厂；`src/host` 保存两端不同的组合。现有 AppLayout 外壳、入口和 transport 实现仍为宿主适配器，不能为了文件一致而改菜单或权限。

**Tech Stack:** 现有 React、TypeScript、motion、TanStack Query、Vitest、Testing Library。

**Spec:** [设计第 4–5 节、F1–F8](../specs/2026-12-05-shared-core-host-boundaries-design.md)；[总计划及执行约束](2026-12-05-shared-core-host-boundaries.md)。

## Global Constraints

- 不修改 API/数据库协议、SaaS 权限、配额和计费策略，不把 UI 可见性当作后端授权。
- 不统一两端所有菜单布局、宿主能力或部署方式，不重写整套设置表单。
- Vibe 保持“第一次打开才挂载，之后切页只隐藏”；独立版生图默认 false，插件现有入口策略不变。
- 前端命令在两个仓库分别执行；不触碰旧移植的无关改动，不整仓格式化、不提交/推送。

## Review Focus

1. 隐藏导航时页面仍合法可达，以及贡献 ID 与现有路由名称不一致：A1/A5。
2. 窄屏扩展按钮未经过 layout 导航处理，或折叠组键盘行为回退：A2。
3. 两张卡片交错保存、首次失败或嵌套 JSON 更新覆盖旧值：A3。
4. Web 未 ready、动态关生图、Vibe 切页及旧 nonce 回调：A5。
5. async attach 在面板关闭后才完成，StrictMode 重复释放：A6。

## 文件分工

两个仓库都创建：

- `src/app/contributions.ts`、`validateContributions.ts`：静态描述与装配诊断。
- `src/app/navigation/NavigationTree.tsx`、`NavigationItem.tsx`：公共导航渲染。
- `src/app/settings/SettingsContributions.tsx`、`src/lib/api/settingsUpdates.ts`：窄 slots、字段 patch 保存。
- `src/app/navigation/useCoreNavigation.ts`、`src/app/navigation/types.ts`：共同状态和跳转语义。
- `src/app/hostUiTypes.ts`、`src/lib/nativeUi.ts`：宿主 UI 窄契约及各仓实现，后者不是 shared。
- `src/app/screens/CoreScreens.tsx`、`ScreenOutlet.tsx`、`src/app/AppShell.tsx`：共同页面工厂及挂载/动画。
- `src/host/navigation.tsx`、`settings.tsx`、`HostApp.tsx`：宿主组合（同路径但实现不要求一致）。
- 新测试集中 `tests/app/`，宿主集成测试为 `tests/host/HostApp.test.tsx`；既有 SettingsScreen/AppLayout/transport 测试继续保留。

修改两端 `src/App.tsx`、`src/components/layout/AppLayout.tsx`、`src/screens/SettingsScreen.tsx`；宿主入口只在 A5 确有必要时调整。独立 SaaS 文件仅作贡献装配，不改 SaaS 后端。

## Task A1: 贡献契约和装配诊断

**Files:** 两端新建 `src/app/contributions.ts`、`src/app/validateContributions.ts`、`tests/app/contributions.test.ts`。

**Interfaces — 本任务定义，后续直接引用：**

```ts
// 导入 ReactNode、LucideIcon、AgentIconPlatform、AppSettingsView。
type ContributionId = `${string}:${string}`;
type ScreenContribution = {
  id: ContributionId;
  route: string; // 保留 "Settings"/"SaaS"/"Vibe" 等既有路由值
  access: { allowed: true } | { allowed: false; fallback: string };
  mount: "while-active" | "after-first-visit";
  render: () => ReactNode; // 纯工厂；hooks 放在其返回的组件内
};
type NavigationItem = {
  kind: "item"; id: ContributionId; route: string; label: string;
  icon: LucideIcon | AgentIconPlatform; visible?: boolean;
  activeFor?: readonly string[]; variant?: "primary" | "standard";
};
type NavigationGroup = {
  kind: "group"; id: ContributionId; label: string;
  items: readonly NavigationItem[]; visible?: boolean;
  collapsible?: boolean; expanded?: boolean; onToggle?: () => void;
  headerActions?: ReactNode; // modality 控件等窄位置，不能替换整棵导航
};
type NavigationNode = NavigationItem | NavigationGroup;
type SettingsTab = "general" | "agents" | "privacy" | "network" | "notifications" | "proxy" | "data" | "logs" | "plugins";
type SettingsSlot = "plugins.cards" | "general.host" | "network.host";
type SettingsContribution = {
  id: ContributionId; slot: SettingsSlot; order: number;
  render: (context: SettingsContributionContext) => ReactNode;
};
type SettingsContributionContext = {
  settings: AppSettingsView;
  onOpenFeature: (screen: string) => void;
  onOpenTab: (tab: SettingsTab) => void;
};
type ContributionIssue = {
  code: "duplicate-id" | "duplicate-route" | "unknown-route" | "invalid-fallback";
  id: string; target?: string;
};
function validateContributions(input: {
  screens: readonly ScreenContribution[];
  navigation: readonly NavigationNode[];
  settings: readonly SettingsContribution[];
}): readonly ContributionIssue[];
```

命名空间 ID 与路由值分离：`standalone:saas` 的 route 仍是 `SaaS`，不迁移历史调用/书签。ID 在同类贡献集合内唯一（导航组与其 item 为同一集合），screen route 全局唯一。fallback 必须指向允许访问的已注册页面，拒绝链/环；`visible:false` 不改变页面 access。

- [ ] **RED：** 新测试创建两个同 ID 描述、同 route 描述、不存在的导航目标、禁用页面循环 fallback；分别断言对应 code。关键断言：
  ```ts
  expect(validateContributions({ screens: [saas], navigation: [hiddenSaas], settings: [] })).toEqual([]);
  expect(saas.access).toEqual({ allowed: true });
  expect(validateContributions({ screens: [saas, saas], navigation: [], settings: [] })
    .map(x => x.code)).toContain("duplicate-id");
  ```
  测试内的 `saas` 是上述类型的 `standalone:saas`/`SaaS` 描述，`hiddenSaas` 指向 SaaS 且 visible=false；不使用真实 provider。
- [ ] **运行 RED：** 两端 `pnpm exec vitest run tests/app/contributions.test.ts`，预期新模块缺失/断言失败。
- [ ] **实现：** 纯函数诊断；不抛异常使整个应用崩溃、不全局注册、不自行读取 SaaS 状态。
- [ ] **GREEN：** 上述命令 + `pnpm typecheck` 通过；空贡献返回空诊断。
- [ ] **checkpoint：** 核对两端新文件内容一致，保存本任务 diff/用例证据，不提交。

## Task A2: 公共导航渲染与各宿主配置

**Files:** 两端创建 `src/app/navigation/NavigationItem.tsx`、`NavigationTree.tsx`、`src/host/navigation.tsx`、`tests/app/NavigationTree.test.tsx`；修改 `src/components/layout/AppLayout.tsx`、`src/App.tsx`、`tests/AppLayout.test.tsx`。S 另创建 `src/saas/contributions.tsx`，修改 `src/saas/index.ts`、`NavigationItem.tsx`（迁移旧出口，确认无调用后移除重复按钮实现）。

**Interfaces:** 消费 A1 的 NavigationNode。导出 `NavigationTree({ nodes, activeScreen, collapsed, onNavigate }: { nodes: readonly NavigationNode[]; activeScreen: string; collapsed: boolean; onNavigate: (screen: string) => void }): ReactElement`。公共 item 接收 A1 item 及相同的 activeScreen/collapsed/onNavigate。

宿主 `useHostNavigation(options: HostNavigationOptions): readonly NavigationNode[]` 保持本宿主 hook/state；S 的 HostNavigationOptions 为 `{ activeScreen: string; modalityVisibility: ModalityVisibility; onModalityVisibilityChange: (visibility: ModalityVisibility) => void; imageGenerationEnabled: boolean }`；P 为 `{ activeScreen: string }`，不增加假能力。该类型留在各自 `src/host/navigation.tsx`，不属于共享接口。S 的 `useSaasNavigationContribution(): NavigationItem | null` 只返回业务描述，由 host 合并。

- [ ] **先锁现状并写 RED：** 在各自 AppLayout 测试锁定完整标签/分组顺序和默认展开状态；公共 renderer 用 fixture 测折叠、headerActions、activeFor 和语言刷新。新扩展窄屏用例：
  ```ts
  fireEvent.click(screen.getByRole("button", { name: "SaaS" }));
  expect(onNavigate).toHaveBeenCalledWith("SaaS");
  expect(screen.getByTestId("app-sidebar")).not.toHaveClass("app-sidebar-drawer");
  expect(screen.queryByTestId("app-sidebar-drawer-backdrop")).not.toBeInTheDocument();
  ```
  使用既有 AppLayout 测试的窄屏/drawer fixture 和 data-testid；不要新增为测试服务的产品文案。另测 Enter 激活、不可见项不存在、组按钮只展开不跳页。
- [ ] **运行 RED：** 两端 `pnpm exec vitest run tests/app/NavigationTree.test.tsx tests/AppLayout.test.tsx`。
- [ ] **实现：** 抽取当前共同 NavButton 样式/无障碍行为；宿主有序配置保留 P 的 Other 和 S 的 modality/系统组。将 systemNavigation 替换为通用 nav 输入；所有 item 都调用 layout.handleNavigate，先关闭 drawer 再跳转。各自 layout 保留拖动宽度、600px drawer 阈值、216/180/320px 宽度及原 storage key；不改布局外壳。
- [ ] **GREEN：** 上述测试及两端 typecheck 通过；人工对照菜单列表，不把某端快照更新成另一端来修测试。
- [ ] **checkpoint：** renderer 两仓一致、host 配置允许不同；记录受影响 App prop 迁移，不提交。

## Task A3: 按字段保存设置，消除本视图交错覆盖

**Files:** 两端创建 `src/lib/api/settingsUpdates.ts`、`tests/app/settingsUpdates.test.ts`。迁移两端 `src/screens/SettingsScreen.tsx`、`AccountsScreen.tsx`、`ClientSetupScreen.tsx`、`src/components/settings/notification-settings.tsx`；S 另迁移 `src/screens/UpdatesScreen.tsx`、`src/components/settings/plugin-management-settings.tsx`；P 另迁移 `src/components/settings/PiiModelSettings.tsx`。保留 `client.ts` 原 getSettings/saveSettings API，不改后端协议。

**Interfaces:**

```ts
type SettingsPatch = Partial<AppSettings> |
  ((latest: Readonly<AppSettingsView>) => Partial<AppSettings>);
type SettingsUpdater = (patch: SettingsPatch) => Promise<AppSettingsView>;
function createSettingsUpdater(io: {
  read: () => Promise<AppSettingsView>;
  write: (settings: AppSettings) => Promise<AppSettingsView>;
}): SettingsUpdater;
export const updateSettings: SettingsUpdater; // 绑定现有 getSettings/saveSettings
```

- [ ] **RED：** 用 deferred read/write 验证每次执行队列项时读取最新值；field patch/函数 patch 均不得提前基于旧快照计算。核心断言：
  ```ts
  const a = update({ image_generation_enabled: true });
  const b = update({ language: "en" });
  await Promise.all([a, b]);
  expect(saved).toMatchObject({ image_generation_enabled: true, language: "en" });
  expect(saved).not.toHaveProperty("ccswitch_deeplink_compat_supported");
  ```
  fixture 的 io.write 更新内存 saved 并返回 view。另测首个 write 拒绝后第二个仍完成；函数 patch 基于前项保存的新 JSON 字符串追加而非覆盖；read 拒绝不调用 write。
- [ ] **运行 RED：** 两端 `pnpm exec vitest run tests/app/settingsUpdates.test.ts`。
- [ ] **实现：** 单模块串行队列，只合并本次 patch；剔除 view-only 的 `ccswitch_deeplink_compat_supported` 再调用现有保存 API。迁移调用点时把 `{...settings, changedField}` 改为 patch，涉及 JSON 内部局部更新使用函数 patch；保持各组件 onSuccess、query invalidation、错误提示及设置语言的行为。
- [ ] **GREEN：** 两端新增测试 + `tests/SettingsScreen.test.tsx tests/AccountsScreen.test.tsx tests/ClientSetupScreen.test.tsx`、typecheck；S 追加 `tests/otoolsClaudeModelMapping.test.tsx tests/UpdatesScreen.test.tsx tests/otoolsPiiModel.test.tsx`，P 追加 `tests/PiiModelSettings.test.tsx`。用 `rg -n '\bsaveSettings\b' src` 核对产品 UI 不再绕过队列；仅原 API 定义与 updater 调用保留。
- [ ] **checkpoint：** 记录能力边界：只保证同一前端 runtime 的写入序列，不声称多客户端/跨进程原子更新；不为此新增后端 revision 协议。不提交。

## Task A4: 设置窄插槽与宿主卡片

**Files:** 两端创建 `src/app/settings/SettingsContributions.tsx`、`src/host/settings.tsx`、`tests/app/SettingsContributions.test.tsx`；修改 `src/screens/SettingsScreen.tsx`、`src/App.tsx`、`tests/SettingsScreen.test.tsx`。S 修改 `src/components/settings/plugin-management-settings.tsx`、`src/saas/contributions.tsx`，回归 `tests/SaasSettingsExtension.test.tsx`。

**Interfaces:** 消费 A1 SettingsContribution 与 A3 updateSettings。`SettingsContributions({ slot, contributions, context }: { slot: SettingsSlot; contributions: readonly SettingsContribution[]; context: SettingsContributionContext }): ReactElement` 按 order、原数组次序稳定渲染。将既有 SettingsScreenProps 导出，移除 saasSettings，增加 `contributions?: readonly SettingsContribution[]`，其他回调语义保持。

为保留“WebService 快捷入口切到 network tab”的现状，使用 A1 的 context.onOpenTab 和 SettingsTab，SettingsScreen 不再重复定义 tab union。

- [ ] **RED：** slots 空数组、稳定排序、卡片错误反馈，以及两端九 tab 原顺序测试；S 测普通设置顶部原有的快捷入口、数据目录、Autostart、ccswitch 兼容和 close-to-tray 均保留，P 不出现。关键断言：
  ```ts
  expect(screen.getAllByRole("tab").map(x => x.textContent)).toEqual([
    "General", "Agents", "Privacy", "Network", "Notifications", "Proxy", "Data", "Logs", "Plugins",
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Web Service" }));
  expect(screen.getByRole("tab", { name: "Network" })).toHaveAttribute("aria-selected", "true");
  expect(coreSave).not.toHaveBeenCalled(); // 打开 tab 不应保存，更不调用 SaaS API
  ```
  fixture 固定语言为 en，使用两端现有 role=tab；不要求 P 拥有 S 的 settings-tab-* ID 或键盘实现，不从待测组件计算期望顺序。
- [ ] **运行 RED：** 两端 `pnpm exec vitest run tests/app/SettingsContributions.test.tsx tests/SettingsScreen.test.tsx`；S 追加 `tests/SaasSettingsExtension.test.tsx`。
- [ ] **实现：** general.host 位于通用页标题后、语言控件前，保持 S 原有块顺序；network.host 在公共 RouteProxyHttpsSettings 前放 S WebServiceSettings；plugins.cards 位于 PluginsSettings 后，S 注入 SaaS 卡片与已有生图管理卡片，P 不添假开关。S 的生图卡片仍属于核心设置保存者，SaaS 卡片自行保存自己的配置，两者不共享凭据 context。
- [ ] **实现宿主工厂：** `useHostSettingsContributions(options: { onImageGenerationEnabledChange?: (enabled:boolean)=>void }): readonly SettingsContribution[]`；同路径两端实现可以不同，P 默认空列表。宿主卡片内部通过 A3 updater 和既有 queryClient 完成保存/刷新；不依赖 SettingsScreen 的私有 mutation 实例。原有 save pending/success/error 状态移入拥有保存操作的宿主卡片，并在原位置展示，不把 SaaS 成功提示混作核心设置成功。
- [ ] **GREEN/checkpoint：** 指定测试、两端 typecheck；已有 SettingsScreen 未收敛的非宿主逻辑不直接整文件覆盖，在 C 中保留 pending。检查共享目录中无 SaaS import，不提交。

## Task A5: 共同导航状态、页面工厂和宿主门禁

**Files:** 两端创建 `src/app/navigation/types.ts`、`useCoreNavigation.ts`、`src/app/screens/CoreScreens.tsx`、`ScreenOutlet.tsx`、`src/app/AppShell.tsx`、`src/host/HostApp.tsx`、`tests/app/CoreNavigation.test.tsx`、`tests/app/AppShell.test.tsx`、`tests/host/HostApp.test.tsx`；修改 `src/App.tsx` 及当前从 App 导入 PoolScopeFocus 的调用处。S 保留并回归 `src/ApplicationEntry.tsx`、`src/main.tsx`、`tests/ApplicationEntry.test.tsx`、`tests/saas/entry.test.tsx`。P 保留 main.tsx 的 registerPanelCloseHook。

**Interfaces:**

```ts
type PoolScopeFocus = { platform: string; scope: "in_pool" | "out_of_pool"; nonce: number };
type ProviderFilterFocus = { provider: string; nonce: number };
type CoreNavigationOptions = {
  initialScreen: string; screenOrder: readonly string[];
  modalityVisibility: ModalityVisibility; imageGenerationEnabled: boolean;
};
type CoreNavigation = {
  screen: string; navigationDirection: MotionDirection;
  sessionPlatform: string | null; sidebarCollapsed: boolean;
  poolScopeFocus: PoolScopeFocus | null;
  clientSetupFocus: ClientSetupFocus | null; accountProviderFocus: ProviderFilterFocus | null;
  navigate(next: string): void; replaceScreen(next: string): void;
  toggleSidebar(): void; openSessions(platform?: string | null): void;
  openClientSetup(focus: ClientSetupFocus): void; openAccountsWithProvider(provider: string): void;
  handleClientSetupFocusConsumed(): void; handleProviderFilterFocusConsumed(nonce: number): void;
  handleDeepLinkImported(platform: string, options?: { joinedPool?: boolean }): void;
  handlePoolScopeFocusConsumed(nonce: number): void;
};
function useCoreNavigation(options: CoreNavigationOptions): CoreNavigation;
function createCoreScreens(context: {
  navigation: CoreNavigation; imageGenerationEnabled: boolean;
  settingsProps: SettingsScreenProps;
}): readonly ScreenContribution[];
type AppShellProps = {
  activeScreen: string; screens: readonly ScreenContribution[];
  navigationDirection: MotionDirection; onFallback: (route: string) => void;
  renderFrame: (content: ReactNode) => ReactNode;
  renderPersistent: (screen: ScreenContribution, active: boolean, content: ReactNode) => ReactNode;
  renderUnknown: (route: string) => ReactNode;
};
function AppShell(props: AppShellProps): ReactElement;
function ScreenOutlet(props: Pick<AppShellProps, "activeScreen" | "screens" | "renderUnknown">): ReactElement | null;
```

types.ts 复用现有 ClientSetupFocus、ModalityVisibility、MotionDirection 类型；PoolScopeFocus 从 App 移出并保留 App 的 type re-export，防止无关模块一起被迫迁移。replaceScreen 用 neutral；navigate 依据宿主 screenOrder 比较方向；旧 nonce 不能清除新 focus。HostApp 保留 readModalityVisibility 初始化及 writeModalityVisibility 持久化，不由公共 hook 重复写入；P 的 Suppliers 兼容 route 由 P contribution 继续指向同一个核心账号页。

createCoreScreens 包含现有共同页面与 modality 页面（含 Suppliers 兼容描述，S 如原来不支持则不装配该描述）；S 的 SaaS/Updates/Vibe 由 HostApp 加入。初始页面 S 保持 PoolGeneral，P 保持 Suppliers。所有既有 route 值保持，id 使用 core:/standalone: 命名空间。screenOrder 各端照原 implementedScreens 顺序配置，不从 nav 可见列表推导。共享页面工厂不 import SaaS/host；页面组件本身尚有的业务差异留在原模块，不顺带移植。

- [ ] **RED：** CoreNavigation 测 Sessions 重置/定向打开、深链统一进入 codex 池、nonce 竞争、隐藏 modality 回退及关闭生图回 Settings 且方向 neutral。AppShell 用计数 fixture 测 keep-alive：
  ```ts
  expect(vibeMounts).toBe(0);
  rerender(makeShell("Vibe"));
  expect(vibeMounts).toBe(1);
  rerender(makeShell("Settings"));
  rerender(makeShell("Vibe"));
  expect(vibeMounts).toBe(1);
  expect(vibeUnmounts).toBe(0);
  ```
  `makeShell` 在测试内按 AppShellProps 提供 route 和 wrapper；再测 while-active 页面切换会卸载、access=false 不调用受限 renderer、unknown route 走原占位、空扩展仍能访问 core。
- [ ] **RED 宿主用例：** S Web 未 ready 时 core screen renderer/getSettings/refreshSaas/LowDiskSpace 查询次数均为 0；认证后 queryClient.clear 先于首次受保护请求。S SaaS disabled 隐藏菜单但保留管理入口；P 不加载 SaaS/独立更新入口；S Vibe 原 fullscreen/隐藏 layout 样式不变。
- [ ] **运行 RED：** 两端 `pnpm exec vitest run tests/app/CoreNavigation.test.tsx tests/app/AppShell.test.tsx tests/host/HostApp.test.tsx`，S 另跑 ApplicationEntry 与 saas/entry 原测试。
- [ ] **实现：** App 变为宿主入口转发；HostApp 保留 query/I18n/Theme/Motion provider 和初始 effect 次序，并在 webReady 后才挂载 AppShell。共享 shell 处理 transient 页面动画及已访问 persistent 页面集合；renderPersistent 由 S 保留 Vibe 的原 wrapper/ErrorBoundary，放在 transient frame/AnimatePresence 外，避免卸载。ScreenOutlet 只渲染当前允许的 transient 页面；fallback 在 shell 验证后通知 onFallback（绑定 replaceScreen），不得调用禁止页面的 renderer。
- [ ] **处理装配错误：** HostApp 用 A1 验证，问题可诊断且不令 core 空白；无效扩展集合不装配，显示宿主已有错误样式，保留合法 core。不要在 render 构造贡献时发请求或条件调用 hooks。
- [ ] **GREEN/checkpoint：** 指定用例、两端 typecheck/build；保留原 ApplicationEntry 的 admin/portal/error 策略和插件 main 的关闭 hook。记录功能对照，不提交。

## Task A6: 异步清理契约与阶段验收

**Files:** S 修改 `src/lib/transport/types.ts`（P 已具备宽类型，不退化）；两端按类型检查结果调整 `src/lib/useTrafficActivity.ts`、`src/screens/AccountsScreen.tsx` 内实际订阅 cleanup。S 回归 `tests/transport/transport.test.ts`，P 回归 `tests/transport/otools-transport.test.ts`、`tests/PanelLifecycle.test.ts`。两端创建 `tests/app/asyncCleanup.test.tsx`，通过 mock transport 驱动实际 useTrafficActivity 订阅/释放，不只测试虚构的 cleanup 函数；不替换两个 transport/index.ts 的实现。

**Interfaces:** 公共 `Unsubscribe = () => void | Promise<void>`；Transport.call/subscribe/isDesktop/destroy 现有签名不变。P `closeTransport(): Promise<void>` 和 `registerPanelCloseHook(root: { unmount(): void }): Promise<void>` 仍只由插件实现，S 不添加假的宿主协议。

- [ ] **RED：** 新 cleanup 测试验证 effect cleanup 返回 void、异步 release 拒绝有错误处理；P 用既有 deferred fixture 增加 attach 未完成时关闭、重复 token/重复 cleanup、release 拒绝时遵守既有 ack 错误策略。关键断言：
  ```ts
  expect(nativeInvoke).not.toHaveBeenCalledWith("__otools_shutdown__");
  expect(hostInvoke).not.toHaveBeenCalledWith("resolve_tools_tab_close_ack", { token: "close-1" });
  // 完成 attach/release 后才允许 ack；不凭固定 sleep 等待。
  ```
- [ ] **运行 RED：** 两端跑 asyncCleanup 及各自 transport 文件；P 追加 PanelLifecycle。
- [ ] **实现：** 只扩大共同类型并修正消费端；调用 release 时立即触发清理，以便插件跟踪 pending，不延迟到未登记的悬空微任务。同步抛错和 Promise 拒绝都处理；React cleanup 不返回 Promise。保留 P 的 liveLog acquire/release 串行引用和 closeTransport 等待链。
- [ ] **任务 GREEN：** 两仓顺序运行 `pnpm typecheck`、`pnpm test:run`、`pnpm build`；测试数量必须非零。P 正常打开/关闭/再打开面板，确认常驻服务未停止。没有真实宿主环境时记录 F7 未验证，不冒充完成。
- [ ] **checkpoint：** 更新总验证记录 A1–A6 证据（阶段最终验收在 A7）和仍 pending 的文件；此时不能声称 Rust 生命周期或双仓校验已完成，不提交。

## Task A7: 收拢现存宿主 UI 调用并完成前端阶段

**Files:** 两端新建 `src/app/hostUiTypes.ts`、`src/lib/nativeUi.ts`、`tests/host/nativeUi.test.ts`；修改两端 `src/screens/AccountsScreen.tsx`、`src/components/skills/SkillsToolbar.tsx`、`src/components/settings/PluginsSettings.tsx`；P 另修改 `src/components/accounts/RouteCredentialExportDialog.tsx` 的 save 调用。S 的原 window position 逻辑只移至 nativeUi，P 不补此功能。已有 `src/lib/openExternal.ts` 保留为窄 adapter；无需移其实现。

**Interfaces:** hostUiTypes 为 shared，nativeUi 是同路径同契约但允许不同的 adapter。

```ts
type DialogFilter = { name: string; extensions: string[] };
type OpenDialogOptions = {
  directory?: boolean; multiple?: boolean; title?: string;
  filters?: DialogFilter[]; defaultPath?: string;
};
type SaveDialogOptions = { title?: string; filters?: DialogFilter[]; defaultPath?: string };
function openFileDialog(options: OpenDialogOptions): Promise<string | string[] | null>;
function saveFileDialog(options: SaveDialogOptions): Promise<string | null>;
function getWindowTopBounds(): Promise<{ y: number; monitorTop: number } | null>;
```

- [ ] **RED：** mock 各端现有 SDK/Tauri shim，验证 open/save 参数和返回值/取消/错误原样转交；S 窗口位置读取保留原 label 与 monitor workArea 优先逻辑，Web 返回 null；P 返回 null 且不发窗口位置命令。明确断言：
  ```ts
  await saveFileDialog({ defaultPath: "ai-switch-diagnostics.jsonl.br", filters: [{ name: "Diagnostics", extensions: ["br"] }] });
  expect(save).toHaveBeenCalledWith({ defaultPath: "ai-switch-diagnostics.jsonl.br", filters: [{ name: "Diagnostics", extensions: ["br"] }] });
  expect(await getWindowTopBounds()).toBeNull(); // P 或 S 的 Web 分支
  expect(windowInvoke).not.toHaveBeenCalled();
  ```
  S 另测有 workArea 的 monitorTop、无 workArea 回退 position、无 monitor 回退 0；SDK 拒绝仍向原 UI 错误逻辑传播。
- [ ] **运行 RED：** 两仓 `pnpm exec vitest run tests/host/nativeUi.test.ts`，预期新 adapter 缺失。
- [ ] **实现：** 把所列消费组件直接 import 的 open/save 换成窄端口；P 的账号导出 dialog 保留 suggested_file_name、JSON filter 和取消提示。S AccountsScreen 将读取 window.__TAURI_INTERNALS__/tauriInvoke 封装进 getWindowTopBounds，原 12px 阈值、500ms poll、2600ms 隐藏延迟及 disposed 逻辑留在原位；不把 P 的 isDesktop=true 当作 S 桌面判断。适配器使用各仓现有 runtime 检测，不新建全局 capability registry。
- [ ] **GREEN：** 两仓 `pnpm exec vitest run tests/host/nativeUi.test.ts tests/AccountsScreen.test.tsx tests/SkillsScreen.test.tsx tests/PluginsSettings.test.tsx tests/lib/openExternal.test.ts`，P 另跑 `tests/RouteCredentialExportDialog.test.tsx`；再顺序运行 `pnpm typecheck`、`pnpm test:run`、`pnpm build`。旧 UI mock 应通过 adapter 的实际调用仍能断言，不能删掉错误/取消用例。
- [ ] **阶段 checkpoint：** A1–A7 全部通过后记录共享文件与 host adapter 清单；检查共享页面图不再直接 import SDK，而是经过 C2 将明确登记的 client/transport/nativeUi/openExternal 端口。真实面板未验证时仍保留 F7 未完成，不提交。
