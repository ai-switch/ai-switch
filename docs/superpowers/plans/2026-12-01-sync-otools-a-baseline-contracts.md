# A：同步基线与公共契约实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 建立固定版本的能力矩阵和可复用验证夹具，防止重复移植与独立版回归。
**Architecture:** 保留既有调用链，先记录基线；用真实命令分发与临时 SQLite/文件夹具验证共享服务，不用文本扫描代替运行测试。
**Tech Stack:** Rust、sqlx、axum、Vitest、TypeScript。
**Spec:** `docs/superpowers/specs/2026-12-01-sync-otools-recent-major-changes-design.md`。

## Global Constraints

继承总计划 `2026-12-01-sync-otools-recent-major-changes.md` 的全部约束、源/目标提交固定值和无自动提交规则。此阶段不改变用户行为。

## Review Focus

- 源 HEAD 移动不能改变本次范围；矩阵按 v0.6.2 的 blob 和提交记录生成。
- 基线失败必须记录具体测试、命令和退出状态，不能以新增失败冒充既有失败。
- Web 查询不得把本机文件路径误当浏览器路径，受限令牌不能调用管理命令。
- 老迁移不得改写；升级和恢复使用合成数据库，不访问生产库。
- server 构建不能通过间接依赖 Tauri State、AppHandle 或 SDK 才能运行。

### A1：能力矩阵与原始基线

**Files:** 创建 `docs/validation/2026-12-01-otools-v0.6.2-sync.md`；只读 `package.json`、`src-tauri/Cargo.toml`、`src/lib/api/*`、两端变更清单。

**Interfaces:** 产出“能力 → 固定源提交/文件 → 目标位置 → 已有/部分/缺失 → 负责子任务 → 验证证据”的矩阵。版本不变，代码不变。

- [ ] 核对原有工作区改动并记录，不清理无关文件；读取固定源提交而非源工作区内容。
- [ ] 将 v0.2.1–v0.6.2 的统计/隐私、插件包、中间件、重放、账号 UI、OAuth、直连、Gemini 分配给 B–E，额外核对 `1ef4aa8` 的会话累计用量去重是否已存在。
- [ ] 先运行 `cargo --target-router-info build --manifest-path src-tauri/Cargo.toml` 并记录逻辑通道，不将机器绝对构建路径写入仓库脚本。
- [ ] 运行 `pnpm typecheck`、`pnpm test:run`、`pnpm release:manifest:test`；在 `src-tauri` 中设置 `$env:CARGO_TARGET_DIR='target-codex'` 后运行 `cargo check`、`cargo test` 与 `cargo check --no-default-features --features standalone-server --bin ai-switch-server`。
- [ ] 写明每条命令的通过数、失败名称、退出码与环境限制；缺失环境先记录阻塞，禁止为了跑通而改变基线逻辑。
- [ ] 检查点：`git diff --check`，只新增验证记录，不提交。

### A2：双传输、迁移和配置恢复夹具

**Files:** 按需扩展 `src-tauri/src/web/handlers/mod.rs` 的测试模块、`src-tauri/src/database/mod.rs` 测试模块、`src-tauri/src/services/config_write_service.rs` 测试；创建 `tests/otoolsSyncApiContracts.test.ts`。共用测试工具优先复用既有夹具。

**Interfaces:** 前端测试捕获真实 API wrapper 的命令与 payload；Rust 测试调用真实 Web 分发与 core 服务，返回统一 `ApiError`；临时数据库通过现有 `create_memory_pool` / `run_migrations` 创建。

- [ ] 为当前已有只读账号/用量命令建立一致性基线测试：已有 wrapper 的字段序列化、缺参错误和 server 分发结果；这些应立即通过，不能伪称 RED。
- [ ] 新增 `management_commands_reject_pool_and_mobile_tokens` 用例，覆盖本次新增命令使用的同一鉴权入口；每项新命令在所属任务补入测试表，不在此阶段提前声明支持。
- [ ] 新增 fixture 测试：基线迁移结构含代表性的账号、配置、历史用量；临时客户端配置含注释、未知字段、原登录信息；夹具本身不得依赖用户 HOME。
- [ ] 在 B1 加入第一条新迁移前运行升级断言确认 RED，再让真实迁移通过；在 B2/E3 新增配置行为前各自先确认失败。A 阶段不提前导入未来生产实现。
- [ ] 验证恢复夹具不触碰真实路径、日志不包含合成令牌；后续传输用例必须同时覆盖桌面注册与 Web 分发，不靠“命令字符串存在”作为唯一证据。
- [ ] 运行 `pnpm exec vitest run tests/otoolsSyncApiContracts.test.ts`；Rust 定向运行 `cargo test --lib web::handlers`、`cargo test --lib database`，再执行仓库完整测试，记录基线差异。
- [ ] 检查点：记录夹具可复用接口和测试证据，`git diff --check`；不提交、不开始 B，直到计划执行已获确认。
