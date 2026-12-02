# 独立版同步 OTools 近期能力实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在保留独立版专属能力的前提下，分阶段补齐 otools-ai-switch v0.6.2 的功能与修复。

**Architecture:** 按业务能力移植，不覆盖工程。共享 Rust 服务通过既有 Tauri 命令与 Web 命令分发暴露，React 共用 API；路由中间件与独立版已有外部插件运行时保持独立。

**Tech Stack:** Rust、Tauri 2、axum、sqlx/SQLite、React 18、TypeScript、Vitest、Testing Library、pnpm。

**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`（用户已批准）。

## Global Constraints

- 直接在 `main` 工作，不创建分支或 worktree。
- 独立版基线固定为 `d64923328f34a75f2aa1d4c83ab908cb1c45a680` / `v0.21.0`。
- 同步源固定为 `862a0d7febaf073611b1fad83aa9901d5085d80c` / `v0.6.2`，不跟随源仓库移动的 HEAD。
- 源仓库仅只读；通过 `git -C <源仓库> show <固定提交>:<路径>` 读取参考实现，不 checkout、不修改源仓库。
- 源仓库路径为 `D:\Repos\xyito\otools\otools-ai-switch`；本文的 `native/...` 均指该仓库固定提交中的路径，目标使用 `src-tauri/...`。
- 2026-12-01 核对时源 HEAD 已到 v0.6.3；该版本新增的余额模拟与金额驱动音效不在本次已批准范围内。
- 保留 Tauri、Web/独立 server、终端、Tailscale、SaaS、外部插件运行时、自动更新及既有发布规则。
- 所有新能力均需清晰声明桌面与 Web/server 的支持边界；远端浏览器不能读取浏览器所在机器的配置或登录文件。
- 新增管理命令复用管理鉴权，不暴露给算力池 Key、SaaS Key 或移动端受限令牌；跨账号/租户数据权限不能因同步放宽。
- 不读取真实令牌、不启动真实 OAuth、不更改真实客户端配置、不操作用户运行中的数据库；测试使用临时目录、模拟端点和合成凭据。
- 保留未知配置字段、现有迁移与校验值、快照/恢复机制、账号来源与供应商语义。
- 迁移文件使用 LF；新增依赖限于固定源版功能确实需要的依赖，记录锁文件与跨平台影响。
- 验证 Rust 前先执行 `cargo --target-router-info build --manifest-path src-tauri/Cargo.toml`；AI 命令设置 `CARGO_TARGET_DIR=target-codex`，物理位置由分流器决定，不硬编码磁盘路径、不创建第三构建通道。
- 在 `src-tauri` 目录执行 Cargo 验证，避免无分流器时把相对 target-codex 建到仓库根目录。
- 每项生产行为先运行新测试确认 RED，再移植最小实现并确认 GREEN；源版既有测试可移植为回归证据，但不能仅测试文件存在或模拟对象调用次数。
- 本次不自动提交、不升版本、不打 tag、不推送；完成任务以差异和验证记录为检查点。保留原有 `.zcode/` 等无关内容。

## Review Focus

1. 迁移与配置写入中途失败：旧数据、旧文件和快照仍可恢复，不半写、不清库；由 A2、E3 验证。
2. Web/桌面命令行为不同或服务无桌面依赖时编译失败：共享服务均可编译，宿主文件能力明确，管理权限不外溢；由 A2 和各功能传输测试验证。
3. 令牌、PII 和请求体进入诊断/审计/CSV：只输出允许字段，不泄露原值；由 B3、C3、E1 验证。
4. 旧账号配置映射到流水线后双重执行或参数丢失：旧开关行为等价、未知字段保留、每个处理阶段只执行一次；由 C1、C3 验证。
5. Gemini 路径模型、工具调用和跨协议流式回复语义漂移：模型选择不被绕过，不静默吞掉不支持内容；由 E4 验证。

## 计划结构与顺序

设计横跨多个子系统，拆成以下可独立验收的子计划。所有子计划继承上述约束、固定版本与设计，不扩大范围。

| 顺序 | 子计划 | 主要交付 | 依赖 |
| --- | --- | --- | --- |
| A | `2026-12-01-sync-otools-a-baseline-contracts.md` | 能力矩阵、基线记录、双传输与升级测试夹具 | 无 |
| B | `2026-12-01-sync-otools-b-usage-privacy.md` | 用量/额度、配置还原、订阅登录、PII 与长对话 | A |
| C | `2026-12-01-sync-otools-c-pipeline-middleware.md` | 插件包、流水线、host effects、诊断与历史重放 | A、B |
| D | `2026-12-01-sync-otools-d-supplier-agent-ui.md` | 供应商与账号界面、Claude 模型选择、智能体界面 | B、C |
| E | `2026-12-01-sync-otools-e-oauth-direct-gemini.md` | 分阶段 OAuth、官方额度、任意客户端直连、Gemini | B、C、D |
| F | `2026-12-01-sync-otools-f-integration-verification.md` | 文档、全量回归、构建/安全/桌面与 server 检查 | A–E |

B 中订阅登录先提供可复用的本机凭据检测/显式导入；E 再接入同一面板的多供应商 OAuth 暂存状态机，不能建立两个互相冲突的账号导入入口。

D 先提供通用智能体容器，E5 增补 Gemini/OpenCode 自动配置与 Cursor 手动指引；不要在后端未接好前把功能显示为已可用。

## 文件与命名边界

- 应用启动与共享状态：`src-tauri/src/desktop.rs`、`src-tauri/src/server.rs`、`src-tauri/src/app_state.rs`，不是复制源版 `runtime.rs`。
- 业务命令：`src-tauri/src/commands/*` + `src-tauri/src/commands/mod.rs` + `desktop.rs` 的 invoke 注册。
- Web 分发：`src-tauri/src/web/handlers/mod.rs` 与既有鉴权/状态。新命令必须真正经分发执行服务，不能只补前端包装。
- 前端契约：`src/lib/api/types.ts`、`src/lib/api/client.ts`、`src/lib/api/commandSupport.ts`，保留旧 API。
- 路由插件采用源版 `models::plugin` / `models::pipeline` / `services::plugin_*` 模块名，命令统一 `plugin_pack_*` / `builtin_plugin_*`；不另造外部插件宿主接口。
- `src/components/settings/PluginsSettings.tsx` 是路由插件包；已有 `plugin-management-settings.tsx` 是外部应用插件，两者名称与导航文案明确区分。
- 不整文件替换 `AccountsScreen.tsx`、`SettingsScreen.tsx`、`AppLayout.tsx`、`route_proxy_service.rs`；按功能块合并，独立版专属字段与入口须有回归测试。
- 最终证据写入 `docs/validation/2026-12-01-otools-v0.6.2-sync.md`；未执行的检查写“未执行”，不得记为通过。

## 执行进度

- [ ] A：基线、能力矩阵与测试夹具。
- [ ] B：统计、订阅、隐私与长对话。
- [ ] C：流水线、中间件与历史重放。
- [ ] D：供应商与智能体体验。
- [ ] E：OAuth、直连与 Gemini。
- [ ] F：整合、文档与最终验证。

以上是后续实现任务；当前仅完成设计和计划，不代表任何业务能力已移植或任何测试已执行。

## 计划自检

- 设计 A–F 均有对应子计划与验收项，已存在的 Codex++/Magpie、图像模态、重试及备份分组只回归不重做。
- 引用源版均固定 v0.6.2，不混入其后发布内容；本机路径只用于定位参考仓库，不写死构建物理路径。
- 公共 API 类型沿用固定源版；Rust 运行时入口适配独立版，不能依赖 OTools EventEmitter/SDK。
- 五项 Review Focus 均已分配到具体任务；真实数据库验证需要授权脱敏副本，没有副本不能声称已验证真实数据。
- 任务检查点不自动 Git 提交；所有生产代码改动留待用户审阅计划并确定执行方式后开始。
