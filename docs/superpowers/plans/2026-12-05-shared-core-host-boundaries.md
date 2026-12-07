# 共享核心与宿主边界实施总计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. 执行方式由用户选择；本计划推荐本会话顺序实施（Native），不自动派发实现子代理。

**Goal:** 将插件版与独立版的通用界面/生命周期契约双向收敛，保留各自功能，并提供可证明、可维护的共享代码检查。

**Architecture:** 先以静态贡献统一前端接入点，再抽取有明确所有权的 Rust 初始化与任务 guard，最后建立文件映射及防漂移工具。不共享整个 AppState，不引入共享包或运行时动态插件系统。

**Tech Stack:** 现有 TypeScript、React、TanStack Query、Vitest/Testing Library；Rust、Tokio、SQLx；Node 内置 test runner 与现有 TypeScript 编译器 API。无新增运行时依赖。

**Spec:** [共享核心与宿主边界设计](../specs/2026-12-05-shared-core-host-boundaries-design.md)

**状态：** 用户在设计交付后要求继续，本轮进入计划编写；本文及三个子计划待用户审阅，尚未实施。设计审读不等于实施验证。

## Global Constraints

- 默认直接在 main；不创建分支/worktree；不 reset、clean、stash、自动暂存既有工作；不读取、修改、删除或暂存 `.zcode/`。
- 不修改 API/数据库协议、SaaS 权限、配额和计费策略，不把 UI 可见性当作后端授权。
- 不统一两端所有菜单布局、宿主能力或部署方式，不重写整套设置表单。
- 不改成 monorepo，不新建共享仓库，不发布 npm 包/crate，不引入新的运行时依赖。
- 本次不附带 PII/费用算法回移、不追新上游、不提交、推送或发布。各任务最后的 checkpoint 指本地 diff/证据，不是 Git commit 授权。
- 不整仓格式化，尤其不顺带格式化大型 `route_proxy_service.rs`。
- 两仓 HEAD 仅标识代码观察起点；独立版工作区含未提交成果，必须同时记录修改前文件内容哈希。

## Review Focus

1. 未鉴权时宿主 contribution 的构造意外触发查询：A5 测试要求 renderer 不被调用，受保护 API 调用数为 0。
2. 生图/SaaS 关闭后错误地禁用所有管理入口：A1/A5 区分显示策略、访问策略，保留合法管理路径。
3. 设置失败后队列阻塞或整对象覆盖其他卡片：A3 强制失败后继续处理，并基于最新设置只合并 patch。
4. shutdown future 被取消或启动中途失败导致任务脱离管理：B1/B3 对部分初始化和可重入等待加测试，不能提前释放 runtime/DLL。
5. 校验缺 peer 时静默成功，或单改 baseline 掩盖漂移：C1/C3 单仓结果明确有限，双仓模式强制对照并显示审查证据。

## 1. 仓库与文件约定

实施时显式传入两个根目录，本文用 `S` 表示独立版、`P` 表示插件版；不能把本机绝对盘符写进工具代码。S 的 Rust 源码前缀为 `src-tauri/src`，P 为 `native/src`。下列“两个仓库”表示在双方各自工作区编辑，不是复制整个目录。

观察基线：S `95e43289092fe4d5361a286dcce2128ee4a13279`；P `c97a843281250bd7edab947af1bf13d0fc2c9b3e`。计划编写前记录 S 104 个已有改动文件（含设计文档）；P 干净。产品文件原有 103 项与本次文档变更分别核对。

执行前只复核 HEAD、状态、所涉路径及哈希；若外部改动改变了接口，先说明差异，不能覆盖以恢复本计划。不要重跑前序所有移植来“重新建立基线”。

## 2. 子计划与依赖

| 顺序 | 子计划 | 独立完成结果 | 依赖 |
| --- | --- | --- | --- |
| A | [前端贡献与宿主组合](2026-12-05-shared-core-frontend.md) | 两端使用共同契约，菜单/设置/路由/关闭面板行为保留 | 设计与当前代码 |
| B | [Rust 生命周期边界](2026-12-05-shared-core-runtime.md) | 三条入口共用小型 runtime 模块，任务可关闭且宿主资源不混用 | 可独立测试；按用户已选顺序在 A 后执行 |
| C | [共享镜像与边界检查](2026-12-05-shared-core-parity.md) | 单仓检查、真实双仓对照、显式 pending 清单及维护说明 | A/B 的实际产物 |

总计划不重复子计划接口；接口只在生产它的任务中定义，后续任务引用其编号。每个子计划都应产出可工作的软件，不允许先把两端入口同时拆坏再等待第三阶段救回。

## 3. 总检查清单

- [ ] A1–A7 完成；两端各自类型检查、前端测试及构建通过，记录未验证的真实宿主场景。
- [ ] B1–B4 完成；三种宿主 Rust 检查/测试通过，插件关闭/重开/卸载验证真实完成或明确列为未完成。
- [ ] C1–C3 完成；真实双仓对照通过，shared/pending/adapter 分开报告。
- [ ] 检查受影响范围之外的前序文件哈希不变；逐一审查两仓 diff，不用整仓格式化消除差异。
- [ ] 在 `docs/validation/2026-12-05-shared-core-host-boundaries.md` 汇总命令、退出码、执行时间、输入哈希、宿主证据和剩余问题。
- [ ] 没有测试、编译、宿主验证或设计验收遗留后才报告整体完成；不据此自动 commit/tag/push。

## 4. 统一验证约定

前端命令在各自仓库根目录执行：

```powershell
pnpm exec vitest run <该任务指定的测试文件>
pnpm typecheck
pnpm build
```

RED 必须是新增断言或待实现接口造成的失败，不是缺依赖/损坏环境。GREEN 必须指定用例真的执行，不能只看退出码而忽略 0 tests。现有行为锁定用例可先通过；抽取组件/契约的新用例仍须先失败后实现。

Rust 命令串行执行。S：

```powershell
cargo --target-router-info build --manifest-path src-tauri/Cargo.toml
$previousTarget = $env:CARGO_TARGET_DIR
try {
  $env:CARGO_TARGET_DIR = 'target-codex'
  cargo test --manifest-path src-tauri/Cargo.toml --lib <任务过滤器>
  # 阶段验收再执行 pnpm rust:check / pnpm server:check / pnpm rust:test
} finally { $env:CARGO_TARGET_DIR = $previousTarget }
```

P 不参与分流；使用原有 `native/target`，不要继承 S 的 target-codex 设置：

```powershell
$previousTarget = $env:CARGO_TARGET_DIR
try {
  Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
  cargo test --manifest-path native/Cargo.toml --lib <任务过滤器>
} finally { $env:CARGO_TARGET_DIR = $previousTarget }
```

以上是计划中的命令，本次编写文档没有运行它们。不得新建第三套 target，也不得把 Cargo 测试并行派到多个任务。

## 5. 设计覆盖与计划自审

| 设计内容 | 任务 |
| --- | --- |
| 页面贡献、访问策略、未知路由 | A1、A5 |
| 导航、drawer、两端配置、SaaS 样式复用 | A2 |
| 设置 slots、保存字段与宿主配置 | A3、A4 |
| provider/auth gate、Vibe、focus 兼容 | A5 |
| async unsubscribe、面板关闭但服务不关 | A6 |
| 文件选择/保存、窗口位置与打开外部链接的窄端口 | A7 |
| prepare、emitter、任务所有权、失败回滚 | B1–B3 |
| 插件卸载、共享 listener、宿主代理环境 | B2–B4 |
| 分类/哈希/对照/依赖检查/维护入口 | C1–C3 |
| 独立后续业务修复候选 | 排除在本计划之外，不自动启动 |

2026-12-05 已完成作者自审：设计覆盖、步骤可执行性、类型/命名一致性、Review Focus 对应测试以及文档篇幅均核对；修正了 P 无 tab ID、S 无 pii_download.configure、Tokio spawn 顺序不等于首次 poll 顺序等具体差异，并补齐 A7 宿主 UI 端口，不另派规划 reviewer。推荐 Native 顺序执行，因为导航、设置和生命周期接口相互依赖，当前两仓还有大量必须保护的既有改动；实施结束时再按所选流程做整体审查。
