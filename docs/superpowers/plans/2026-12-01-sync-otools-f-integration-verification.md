# F：整合、文档与发布前验证计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 合并 A–E 的改动与独立版专属能力，补齐中英文文档和迁移说明，并完成不自动发布的全量验证记录。
**Architecture:** 只做冲突消解、文档和验证，不新增业务能力；以真实命令输出为证据，能力矩阵与验证记录逐项对应。验证覆盖桌面、Web/server、插件运行时与发布 manifest，构建通道只允许 dev/AI 两条。
**Tech Stack:** Rust、Cargo、pnpm、Vitest、TypeScript、Node 测试、Git。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

- 继承总计划 `2026-12-01-sync-otools-recent-major-changes.md`，依赖 A、B、C、D、E 全部完成；源固定 `862a0d7febaf073611b1fad83aa9901d5085d80c` / v0.6.2，目标基线 v0.21.0。
- 不在本阶段新增功能、不升版本、不写死发布资产、不提交、不打 tag、不推送；保留 `.zcode/` 等无关工作区改动，不清理他人或未跟踪文件。
- 验证使用合成数据、临时目录与模拟端点；不读取真实令牌、不启动真实 OAuth、不改用户运行中的数据库或客户端配置；日志、导出、审计中不得出现凭据或 PII 原值。
- Rust 验证前先执行 `cargo --target-router-info build --manifest-path src-tauri/Cargo.toml` 取得物理目录；AI 命令在 `src-tauri` 设置 `$env:CARGO_TARGET_DIR='target-codex'`，不写死 `E:\Temp\Rust` 等机器路径，不创建第三套构建通道。
- 文档中的路径使用目标仓布局 `src-tauri/...`，不假定 OTools SDK、插件 ABI 或源仓 `native/...` 目录存在；新增文案同时提供中英文。
- 下列均为待执行步骤；每项记录真实命令、退出状态与证据，未执行或无法执行的项写“未验证”，不记为通过，也不以放宽断言掩盖既有失败。

## Review Focus

- F1：独立版 Tauri/Web/server、终端、Tailscale、SaaS、自动更新、备份分组清理与外部插件运行时不得因合并消失；路由插件包与应用插件保持独立命名空间。
- F1：迁移只追加、checksum 完整、LF 换行，v0.21.0 合成库可升级与回滚；公开 API 与 `commandSupport.ts` 的真实宿主能力一致。
- F2：文档不混入源版发布目录假设或真实凭据示例；中英文更新记录一致，构建说明不绑定单机磁盘路径。
- F3：所有检查有实际输出和退出码；基线失败与新增失败可区分，新增失败必须定位并修复；不产生额外 target 目录或临时大文件。
- F3：验证记录明确未完成项、已知基线失败和后续版本拆分建议；不把未执行的真实账户/真实数据库检查写成已通过。

### F1：冲突合并与独立版专属能力回归

**Files:** 按冲突结果局部修改 A–E 触及的 `src-tauri/src/{commands,core,services,adapters,web}`、`src/lib/api/{types,client,commandSupport}.ts`、`src/screens/*`、`src/components/*`、`src/lib/i18n.tsx`；只读核对 `src-tauri/src/{desktop,server,app_state}.rs`、`src-tauri/migrations/*`、`src-tauri/src/database/migration_checksums.txt`。

**Interfaces:** 保持旧 API wrapper、命令名与返回字段向后兼容；B/E 的订阅与 OAuth 共用单一导入入口，C 的路由插件包与 `plugin-management-settings.tsx` 的外部插件互不覆盖；`docs/validation/2026-12-01-otools-v0.6.2-sync.md` 的能力矩阵作为合并清单。

- [ ] 逐项核对矩阵：已存在能力只做回归，缺失能力只保留 A–E 的实际实现；删除仅适用于源版的路径、文案与目录假设，不删除独立版专属字段。
- [ ] 加入 `standalone_only_entry_points_survive_merge`：桌面/Web/server、终端、Tailscale、SaaS、更新、备份分组清理、图像模态、导入入口与外部插件均可从原导航到达；路由插件包单独可达。
- [ ] 加入 `migration_checksums_match_appended_files` 与 `config_round_trip_keeps_unknown_keys`：所有新增迁移/checksum 一一对应且 LF，v0.21.0 合成库升级后旧行与配置未知字段保留，失败可用 A2 夹具恢复。
- [ ] 运行 `pnpm typecheck`、`pnpm exec vitest run tests/otoolsSyncApiContracts.test.ts tests/AccountsScreen.test.tsx tests/ClientSetupScreen.test.tsx` 及相关 Rust 定向测试；冲突合并导致的失败在此修复，既有基线失败单列。
- [ ] 检查点：`git diff --check`，核对差异只含同步范围；不提交，不把尚未验证的 E 能力标记为完成。

### F2：文档、迁移说明与双语验证记录

**Files:** 更新 `README.md`、`README-EN.md`、`docs/saas-license.md`、`docs/saas-operations.md` 中受影响的说明；按需补充 `docs/plugins/`、`examples/middleware/` 的目标版说明；完善 `docs/validation/2026-12-01-otools-v0.6.2-sync.md`；`src/lib/i18n.tsx`、`src/saas/i18n.tsx` 只补缺失文案。

**Interfaces:** 验证记录按“能力 → 子任务 → 命令/测试 → 结果 → 证据 → 限制”组织；中英文 README 描述同一功能集合；迁移说明列出 v0.21.0 升级步骤、失败恢复与配置兼容边界。

- [ ] 更新中英文 README：新增账号/额度/隐私、插件包与流水线、OAuth/直连/Gemini 的用户可见能力，保留桌面/Web/server、终端、Tailscale、SaaS、更新与插件运行时的原有说明。
- [ ] 补齐 API/中间件文档与示例：hook/action 与 C3 契约一致，宿主能力白名单、安装目录和安全边界按目标版描述，移除 OTools SDK 前提与源仓路径假设。
- [ ] 编写迁移说明：新增迁移文件、checksum、从 v0.21.0 升级与回滚步骤、旧配置未知字段处理、失败后快照恢复；不写入真实凭据或示例令牌值。
- [ ] 完成双语验证记录：逐项写入 A–E 的真实测试/命令结果，真实 OAuth/账户/数据库/浏览器几何观察未执行的部分明确写“未验证”，记录构建通道与物理路径只写为分流器输出的逻辑说明。
- [ ] 检查点：中英文逐段对照，文档不出现机器绝对路径、真实 Key/令牌或源版发布目录假设；`git diff --check`，不提交。

### F3：全量回归、构建通道与交付收尾

**Files:** 只读运行验证命令；按需更新 `docs/validation/2026-12-01-otools-v0.6.2-sync.md` 的 F 段；不修改 `package.json` 版本、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 版本或发布脚本。

**Interfaces:** 验证清单固定为 `pnpm typecheck`、`pnpm test:run`、`pnpm release:manifest:test`、`pnpm rust:check`、`pnpm rust:test`，并补充 `pnpm server:check`、`pnpm aplg:runtime:test`、`pnpm aplg:devkit:test`、`pnpm build`；每条写实际命令、通过/失败数与退出码。

- [ ] 先运行 `cargo --target-router-info build --manifest-path src-tauri/Cargo.toml` 记录逻辑通道；在 `src-tauri` 用 `$env:CARGO_TARGET_DIR='target-codex'` 执行 Rust 检查，确认不存在根目录 `target/`、额外 `target-*` 或 `.codex-run/**/target` 等第三通道；临时产物清理，占用目录先停止对应 dev/调试进程。
- [ ] 运行全部前端、Rust、server、插件运行时与发布 manifest 检查；新增失败定位到具体 A–E 改动并修复，既有失败保留原始输出并标注为基线，不用跳过、删除或放宽断言换通过。
- [ ] 运行 `git diff --check` 并审查全部差异：无真实凭据/令牌/流量工件、无临时大文件、日志与审计只含允许字段；合成数据与模拟端点不进入仓库。
- [ ] 复核桌面与 Web/server 边界：管理命令拒绝受限令牌，远端浏览器不能读写宿主配置/登录文件，B2/E1 单一导入入口、两个插件系统、独立版专属导航与设置同时可用；不能实际观察的项标注“未验证”。
- [ ] 在验证记录输出未完成项、已知基线失败、真实账户/数据库/几何观察的验证限制与后续版本拆分建议；核对能力矩阵所有条目标记与证据一致。
- [ ] 检查点：所有检查点均留差异和证据，不自动提交、不升版本、不打 tag、不推送；未全部通过时不得声明整个同步完成。
