# D：供应商、账号与智能体界面对齐实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 对齐紧凑供应商工具栏、账号模型映射、Claude 模型选择和智能体接入体验，同时保留独立版专属导航与操作。
**Architecture:** 在现有 AccountsScreen、ClientSetupScreen 和 AppLayout 按块合并源组件；共用 B/C 服务，不重建账号模型或另设导入入口。客户端真实配置能力由 D2/E3/E5 提供，界面只能按实际支持状态展示。
**Tech Stack:** React、TypeScript、Testing Library、Vitest、Rust 配置适配器。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

- 继承总计划 `2026-12-01-sync-otools-recent-major-changes.md`，依赖 B、C；固定源提交 v0.6.2，不跟随移动 HEAD。
- 禁止整文件覆盖 `src/screens/AccountsScreen.tsx`、`src/screens/SettingsScreen.tsx`、`src/components/layout/AppLayout.tsx`；保留独立版 `DeleteClaudeBackupGroupInput`、备份分组清理、独立版本字段及现有终端/Web/Tailscale/SaaS/更新入口。
- 沿用相邻组件的布局、焦点和弹层惯例，只修改本次对齐范围；不借同步全站换肤或重新组织独立版专属导航。
- B2 订阅登录与 E1 OAuth 共用账号导入区域；D 不创建第二套导入状态机，也不把 E 未完成的 Gemini 接入标记为可用。
- 所有新测试只用合成账号、临时配置与 mock API，不改真实客户端配置。Rust 在 `src-tauri` 设置 `$env:CARGO_TARGET_DIR='target-codex'` 后执行。
- 下列检查尚未执行；每项记录实际结果，检查点不自动提交。

## Review Focus

- D1：筛选切换/清空/删除供应商后选中状态应自洽；窄屏、滚动容器和门户弹层不遮挡操作。
- D2：账号模型映射、Claude 槽位与 `/model` 列表使用相同模型池；删除/禁用账号后不会留下失效选择。
- D2：写 Claude 配置须幂等并保留未知字段，失败和并发冲突不得破坏原登录信息或快照。
- D3：桌面与 Web 根据真实宿主能力显示动作，Cursor 手动 BYOK 不伪装自动完成，未实现的 Gemini 不显示已配置。
- D3：独立版导航、终端和备份分组等能力不能因源版结构重排消失。

### D1：紧凑供应商工具栏与筛选弹层

**Files:** 创建 `src/components/accounts/SupplierFilterMenu.tsx`、`src/components/accounts/SupplierFilterSelect.tsx`、`tests/otoolsSupplierFilters.test.tsx`；局部修改 `src/screens/AccountsScreen.tsx` 和当前账户列表样式。固定源参考 `ed7a4d6`、`4111619`、`69c8e2f`、`8a81b00` 在 v0.6.2 的最终文件。

**Interfaces:** 沿用固定源两个筛选组件的 props 与现有账号筛选状态类型；筛选只改变展示，不改变账号原供应商/来源/模型数据。使用既有弹层定位组件，不新增另一套全局浮层管理器。

- [ ] 在 `tests/otoolsSupplierFilters.test.tsx` 加入 `filters_compose_vendor_source_model_and_slot`、`clearing_or_removing_vendor_keeps_valid_selection`，断言组合筛选结果、清空状态和无结果提示，不依赖按钮 DOM 顺序。
- [ ] 加入 `filter_menu_keyboard_dismiss_and_focus_return`、`account_model_hover_does_not_block_actions`，验证 Escape/焦点恢复、菜单互斥与模型 hover 不拦截点击；几何遮挡另留真实渲染验收，jsdom 通过不等于定位正确。
- [ ] 运行 `pnpm exec vitest run tests/otoolsSupplierFilters.test.tsx` 观察缺失交互 RED，再局部合并紧凑工具栏、筛选与定位修正，保留已有批量操作和账号行行为。
- [ ] 重跑定向测试、`pnpm typecheck` 和完整前端测试；在实际页面检查窄/宽窗口、页面滚动、容器边缘、弹层叠放与模型 hover，记录尺寸/观察或明确未执行。
- [ ] 检查点：审查 AccountsScreen 差异仅涉及相关块，`git diff --check`，不提交。

### D2：账号模型映射、Claude 槽位与原生模型选择器

**Files:** 创建 `src-tauri/src/adapters/route_config/claude_model_picker.rs`、`tests/otoolsClaudeModelMapping.test.tsx`；按需合并 `src/components/accounts/ModelMappingSummary.tsx`、`src/lib/api/types.ts`、`src/screens/AccountsScreen.tsx`；修改 `src-tauri/src/adapters/route_config/mod.rs` 和现有 Claude 槽位/配置服务与对应命令，沿用 B2 配置写入夹具。固定源参考 `5d791c8`、`dbeda9f`。

**Interfaces:** 模型映射/槽位计划沿用固定源 DTO，并保留独立版扩展字段；`claude_model_picker` 的公开函数、参数/返回类型严格复用固定源模块，由现有配置写入服务调用。模型来源使用当前统一模型池，不把显示名称当上游模型 ID。

- [ ] 加入 `claude_model_picker_uses_mapped_pool_and_slot`、`claude_model_picker_excludes_disabled_or_removed_accounts`，断言映射模型、槽位切换和 Claude Code `/model` 候选一致，重复模型稳定去重，空池不制造虚构候选。
- [ ] 加入 `claude_model_picker_write_is_idempotent`、`claude_model_picker_conflict_preserves_original`：两次写入无额外变化，注释/未知字段按现有格式规则保留，并发改动和模拟写失败保留原配置及可恢复快照。
- [ ] 运行 `cargo test --lib claude_model_picker`、`pnpm exec vitest run tests/otoolsClaudeModelMapping.test.tsx` 先捕获新行为 RED；再移植最小适配器和映射/槽位联动，不能覆盖独立版备份组删除逻辑。
- [ ] UI 测试断言切换账号后映射摘要/选择列表同步、删除槽位账号后的明确状态，以及 `DeleteClaudeBackupGroupInput` 相关原测试继续通过。
- [ ] 重跑相关 Rust/前端测试、双传输契约及 server 检查；未实现的宿主配置命令继续受限，不能只为显示按钮而放开 Web 权限。
- [ ] 检查点：记录模型池到 `/model` 的数据路径及配置冲突恢复证据；`git diff --check`，不提交。

### D3：智能体列表、详情、设置与导航容器

**Files:** 局部修改 `src/screens/ClientSetupScreen.tsx`、`src/screens/SettingsScreen.tsx`、`src/components/layout/AppLayout.tsx`、`src/lib/agentClients.ts`、`src/lib/api/commandSupport.ts`；按块对齐 `src/screens/GatewayScreen.tsx` 的入口；创建 `tests/otoolsAgentSetup.test.tsx`。固定源参考 `fc7a5d4`、`d9d762f`、`06b3965`、`7c5186b`。

**Interfaces:** 沿用既有客户端 key、导航路由与 capability 查询，B2 导入服务/C 的插件设置分别接入其已有区域；E5 补充 Gemini/OpenCode/Cursor 的实际适配后更新同一能力表，不新增伪造“已配置”字段。

- [ ] 加入 `agent_list_expand_detail_retains_selection`、`agent_setup_reports_real_capability`，断言列表行/展开详情、复制信息、加载/错误状态，以及未支持的 Web 宿主动作明确不可用。
- [ ] 加入 `standalone_navigation_and_backup_actions_survive_alignment`，对照目标原入口验证终端、Web、Tailscale、SaaS、更新和备份组仍可达；路由插件包与应用插件各自可达，原导航路径不被源版覆盖。
- [ ] 运行 `pnpm exec vitest run tests/otoolsAgentSetup.test.tsx` 观察新增布局/状态行为 RED；原有独立版入口属于基线回归，应直接通过，不为了 RED 删除功能。
- [ ] 按源分块对齐列表/详情/设置和导航，保持既有客户端配置 API；Gemini 显示真实未接入状态，Cursor 只显示手动 BYOK 指引，B2/E1 共用单一导入入口。
- [ ] 重跑相关 UI、API 支持矩阵、`pnpm typecheck` 与完整前端测试；实际页面检查窄屏/键盘导航/滚动与弹层，无法观察的项登记未执行。
- [ ] 检查点：矩阵将已实现的容器与依赖 E 的后端能力分开记录，不提前标为全功能完成；`git diff --check`，不提交。
