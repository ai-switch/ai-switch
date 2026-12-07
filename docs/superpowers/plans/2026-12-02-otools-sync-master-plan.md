# otools 功能同步总实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 以插件版 OT 当前 `main` 的共同功能为行为基线，在独立版完整实现真实 OAuth、可执行内置脚本协议、Gateway/设置页和 Traffic/replay/模拟器，同时保留并解耦 SaaS 及独立版专属能力。

**Architecture:** 先把 SaaS 与通用 UI 的接缝收敛到 `src/saas` 边界，再按子系统迁移 OT 行为。目标版 Rust 命令、账号池和 route-proxy 保持为集成底座；协议/字段差异用窄适配层解决，不重写独立版业务存储。

**Tech Stack:** React、TypeScript、Vitest、Tauri、Rust、Tokio、SQLite、QuickJS。

**Spec:** `docs/superpowers/specs/2026-12-02-otools-sync-saas-decoupling-design.md`

## 基线与全局约束

- OT 源：`D:\Repos\xyito\otools\otools-ai-switch`，`main`，提交 `d2133d9a308586bc6307f7402f4c35c707009fe6`。
- 目标：独立版 `main`，HEAD `23265d828ce03485e4b5cd5f8ac291d33b025a6c`（`v0.22.0`）加当前工作区改动；开始实施前记录并保护既有脏文件，不回滚、不覆盖无关差异。
- 在 `main` 直接实施；不创建分支或 worktree。
- OT 是共同功能行为基准；SaaS、图片生成、MCP、Skills、Vibe/终端工作区、独立账号池及其他独立版功能不得被覆盖删除。仅排除 Terminal OAuth adapter。
- 安全措施不得成为缺功能的理由；仍须避免凭据进入日志、校验 OAuth callback/state、限制脚本执行时长/内存/体积，并约束图片抓取 SSRF。
- Rust AI 检查使用 `CARGO_TARGET_DIR=target-codex`；不得创建其他 Cargo target 通道或写死本机绝对构建路径。
- 每个行为先添加能复现缺失的测试并确认 RED，再做最小实现并确认 GREEN；计划执行完成后运行全量检查。
- 当前工作区已有改动归用户/前序任务所有，不擅自提交、清理或发布。

## 关注的输入与失败模式

1. OAuth 在取消、超时、关闭窗口或进程清理失败时不得晚到导入凭据；由 OAuth 任务的生命周期测试覆盖。
2. OAuth callback 的 state、issuer/host、PKCE verifier 或授权 URL 不匹配时拒绝完成且不泄露 token；由 OAuth adapter 测试覆盖。
3. OT 脚本缺 hook、抛异常、超时或返回无效结构时不得破坏请求；由脚本宿主及 route-proxy 集成测试覆盖。
4. replay 分页 cursor 重复、时间范围无效、无金额/未知币种时不得死循环或伪造账单；由 Traffic adapter/replay 测试覆盖。
5. SaaS 关闭或 SaaS API 不可用时，OT 核心页面、设置和导航仍可用；由 SaaS 边界测试覆盖。

## 子计划顺序

这些工作流相互独立，因此拆分为单独计划。按下列顺序实施：SaaS 解耦先行；之后内置脚本、OAuth、Gateway/Settings、Traffic 可分别执行；最终做跨模块全量对标。

1. `docs/superpowers/plans/2026-12-03-saas-boundary-decoupling.md`
2. `docs/superpowers/plans/2026-12-03-builtin-script-protocol.md`
3. `docs/superpowers/plans/2026-12-03-oauth-real-adapters.md`
4. `docs/superpowers/plans/2026-12-03-gateway-settings-sync.md`
5. `docs/superpowers/plans/2026-12-03-traffic-replay-simulation.md`

## 跨计划最终验收

- `pnpm typecheck`、`pnpm test:run`、`pnpm build` 全部通过。
- 在 PowerShell 先设 `$env:CARGO_TARGET_DIR='target-codex'` 后，`pnpm rust:check`、`pnpm rust:test` 通过；运行时不得生成第三套 target 目录。
- `git diff --check` 通过；工作区中与本任务无关的既有变更仍保持原样。
- 对照 OT 基线逐项复核 OAuth（Claude/Gemini/Grok）、内置脚本执行协议、Gateway、设置、Traffic live/replay/simulation；对照独立版基线复核 SaaS 和独立功能未丢失。



## 最终收口状态（2026-12-04）

本总计划列出的五个子计划均已完成实施与自动化验收。此前的 SaaS 解耦、内置脚本及 v0.23.0 发布未重复实施；本次只收口后三个子计划及跨模块回归。

| 子计划 | 状态与边界 |
| --- | --- |
| SaaS boundary decoupling | 前批已完成，保留导航/设置扩展插槽；本轮完整回归通过 |
| builtin script protocol | 前批 Task5及独立审查修复已归档；本轮完整回归通过 |
| OAuth real adapters | Tasks1–5完成；真账号/真实CLI联网授权仍是人工验收，不复制Terminal OAuth adapter |
| Gateway / Settings | Tasks1–5完成；保留独立与SaaS能力，不展示目标runtime尚未实现的PII原生推理开关 |
| Traffic / Replay / Simulation | Tasks1–5完成；基于真实usage事实，缺少live charge不造费用，回放派生排序性能仍待大库实测 |

- 最终：typecheck/build通过；Vitest **135文件/1426 passed**；Rust **2613 passed/15 ignored/0 failed**，main/doc-tests通过；rust:check/server:check通过；manifest **64/64**；定向rustfmt及git diff --check通过。
- 15 ignored包含2个由父测试显式启动的离线fixture child与13项原有外部资源/人工测试；不是把新增功能测试改为忽略。
- 最终为作者自审，不宣称fresh-context/独立复审；全部裁定、PII/JSON/费用边界、人工未测项及验证证据见 `docs/validation/2026-12-04-remaining-otools-sync.md`。
- 当前工作区未提交/推送，HEAD和v0.23.0仍为95e4328，版本配置不变；.zcode未触碰。不等于“OT所有版本所有功能零差距”，不自动启动发布或待发送队列中的其他任务。


## PII / live 费用补齐修订（2026-12-04）

本计划上文的“已完成”仅记录前序已实现范围，不意味着可把 PII 原生推理和 live charge 缺失当作永久能力边界。两项已继续实际移植，绑定 `2026-12-04-pii-live-charge-completion.md`；实现、独立只读审查和最新全量验证以 `../../validation/2026-12-04-pii-live-charge-completion.md` 为准。旧测试数及旧源码快照不再作为当前工作区全部功能完成的证据，真实账号/生产模型质量等人工验收仍明确列出。
