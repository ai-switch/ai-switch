# 共享代码镜像与边界检查实施计划（C）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让公共代码漂移、误导入宿主实现和未完成同步可见、可复现，且不会自动覆盖两个仓库。

**Architecture:** 两仓保存版本化映射契约与各自角色。Node 只读检查器分单仓基线检查和显式双仓对照；TypeScript 编译器 API 检查前端依赖，Rust 仅对本次模块声明边界并辅以两端编译测试。

**Tech Stack:** Node 内置 fs/path/crypto/test，项目现有 typescript；不用新依赖、不自动 fetch、不改远端 workflow。

**Spec:** [设计第 7 节、S1–S4](../specs/2026-12-05-shared-core-host-boundaries-design.md)；[总计划](2026-12-05-shared-core-host-boundaries.md)。

## Global Constraints

- 只有双仓模式成功才能声称本次范围内真实双仓一致；pending/adapter 不计为 shared。
- shared 只正规化 CRLF/LF，不忽略空格、注释、导入或业务差异。
- 检查工具不自动复制、覆盖、更新 expected hash 或接收新基线；不 fetch/push，不读 `.zcode/`。
- 路径全为角色相对路径；peer 通过参数传入，不写死本机路径，不要求 CI 有 sibling checkout。
- 检查范围外不是已共享；新增范围内文件必须分类，不用大范围 ignore 掩盖差异。

## Review Focus

1. 路径逃逸、Windows 盘符/UNC、symlink/junction 或大小写冲突：C1 在读取前拒绝。
2. peer 只是本仓别名/同一 realpath，或角色相同：C1 不能当双仓成功。
3. 检查途中文件变化/HEAD 切换：C1/C3 拒绝把混合输入写成成功证据。
4. 经 barrel/alias/dynamic import 间接导入 SaaS/SDK：C2 测试传递路径，不只扫字符串。
5. 改 expected hash 或删分类项让单仓通过：C3 明确工具局限，双仓和独立审查证据不可省。

## 文件分工

两仓新建 `scripts/shared-core/{schema.mjs,snapshot.mjs,check.mjs,boundaries.mjs,cli.mjs}` 及同目录 `schema.test.mjs`、`check.test.mjs`、`boundaries.test.mjs`；`config/shared-core.json` 保存版本化契约；`docs/shared-core-sync.md` 保存运行方法。修改两端 package.json 只加本地命令，不更新版本、不改 lockfile/CI。

A/B 产物必须先完成并通过测试，才能逐项标 shared。脚本文件可列 shared，但 manifest 本身不存自己的 hash：比较双方契约字段以避免自引用。本轮生成实现计划不会提前创建这些产品脚本/配置。

## C1：映射 schema、快照和双模式检查

**Interfaces — 由 schema.mjs 的 JSDoc typedef 定义，JSON 使用同名字段：**

```ts
type RepoRole = "standalone" | "plugin";
type Entry = {
  id: string; kind: "shared" | "host-adapter" | "pending";
  paths: { standalone: string | null; plugin: string | null };
  sha256?: string; // shared 必填，64 个小写十六进制；其他分类禁止此字段
  reason?: string; contract?: string; nextTask?: string;
  tests: string[]; // role:path 形式，例如 standalone:tests/app/AppShell.test.tsx
};
type SnapshotOrigin = {
  head: string; dirty: boolean; files: Record<string, string>; // 正规化内容 SHA-256
};
type Manifest = {
  version: 1; localRole: RepoRole;
  coverage: Record<RepoRole, { directories: string[]; files: string[] }>;
  entries: Entry[];
  baselineEvidence: {
    standalone: SnapshotOrigin; plugin: SnapshotOrigin;
    validation: string; // 仓库相对 Markdown 证据路径，明确是历史输入快照
  };
};
type CheckResult = {
  mode: "local" | "pair";
  status: "local-baseline-ok" | "pair-ok" | "failed";
  peerChecked: boolean;
  counts: { shared: number; adapters: number; pending: number };
  issues: { code: string; entry?: string; path?: string; message: string }[];
  observed: Partial<Record<RepoRole, SnapshotOrigin>>;
};
function validateManifest(value: unknown): Manifest; // 无效时 throw Error，CLI 转为 failed
function normalizedSha256(bytes: Uint8Array): string;
async function readSnapshot(root: string, manifest: Manifest): Promise<SnapshotOrigin>;
async function checkLocal(options: { root: string }): Promise<CheckResult>;
async function checkPair(options: { root: string; peer: string }): Promise<CheckResult>;
```

Entry 规则：shared 必须双方路径存在且一个 sha256；adapter 允许单端 null，必须 reason/contract；pending 必须双方路径、reason/nextTask，baselineEvidence.files 保存观察值。id/角色路径不能重复；路径只允许相对、正斜杠、无 `..`/盘符/空段。管理范围内禁止 symlink/junction 文件或目录，检查 realpath 确认在所选 root 内；拒绝 `.zcode` 任意路径，不扫描仓库范围外内容。

- [ ] **RED schema：** 缺 role/version、shared 单端缺路径、重复 id/path、大小写碰撞、adapter 缺 reason、pending 缺 nextTask、非 64 位 hash、越界路径均拒绝。JS fixture 不依赖真实仓库。
- [ ] **RED snapshot/check：** Node temp 目录创建最小两仓，测试正常、CRLF、字节差异、缺 peer、同 realpath、同 role、缺文件/未分类、双方 manifest 契约不一致、输入变更。核心断言：
  ```js
  assert.equal(normalizedSha256(Buffer.from('a\r\nb\r\n')), normalizedSha256(Buffer.from('a\nb\n')));
  assert.notEqual(normalizedSha256(Buffer.from('a \n')), normalizedSha256(Buffer.from('a\n')));
  assert.equal((await checkLocal({ root })).status, 'local-baseline-ok');
  assert.equal((await checkLocal({ root })).peerChecked, false);
  assert.equal((await checkPair({ root, peer: missing })).status, 'failed');
  ```
  输入变更 fixture 使用注入的读文件/读取 HEAD seam（内部函数参数即可，不加 CLI 后门）使第二次读取返回不同字节，断言 issue.code=`input-changed`。
- [ ] **运行 RED：** 两端 `node --test scripts/shared-core/schema.test.mjs scripts/shared-core/check.test.mjs`，新接口未实现应失败。
- [ ] **实现：** UTF-8 严格解码，仅替换 CRLF 为 LF；BOM、裸 CR、空格均不折叠。readSnapshot 只读 manifest 管辖路径；child_process 使用 argv 数组调用 git rev-parse/status，不拼 shell，不读凭据。dirty 表示管理文件是否与当前 HEAD 内容相同或未跟踪，不把无关工作区变化当对应文件已提交。
- [ ] **实现双仓核对：** manifest 除 localRole 外的契约及 baselineEvidence 应一致，比较共享源文件的两边 hash 和 expected hash。开始/结束重读受管文件 hash、HEAD、manifest；变化即失败。缺 peer 返回 peer-missing，不能隐式降级。CI 单仓 local-only 明确输出历史基线含义。
- [ ] **GREEN/checkpoint：** 正反例通过，测试夹具不写真实根目录，不自动“修复”差异；本步骤不创建真实 shared 基线以掩盖 A/B 尚未完成。

## C2：依赖边界检查与安全的局部例外

**Files:** 两端 boundaries.mjs、boundaries.test.mjs；schema/check 增加下述 boundary 契约（manifest version 仍是本轮未发布的 1）。

**Interfaces:**

```ts
type BoundaryRules = {
  ts: {
    roots: string[];
    forbiddenPaths: string[];
    forbiddenPackages: string[];
    ports: { path: string; reason: string; contractTest: string }[];
  };
  rust: { roots: string[]; forbiddenModules: string[] };
};
// Manifest 新增 boundaries: Record<RepoRole, BoundaryRules>
async function checkBoundaries(root: string, rules: BoundaryRules): Promise<CheckResult["issues"]>;
```

TS roots 为 A 新共享目录及 settingsUpdates；禁止 paths=`src/host`、`src/saas`，禁止 packages=`otools-plugin-sdk`、`@tauri-apps/api`（含子路径）、`@tauri-apps/plugin-*`。使用各仓实际 tsconfig 解析模块，遍历静态 import/export、import() 字面量和 import type/re-export 链；共享图中无法静态解析的动态 specifier 报 unsupported-dynamic-import，不假装通过。不能仅禁止直连而允许 shared→barrel→SaaS。

窄 ports 是传递图中有理由的适配器叶子：初始为 `src/lib/api/client.ts`、`src/lib/transport/index.ts`、A7 的 `src/lib/nativeUi.ts`、现有 `src/lib/openExternal.ts`。分别指定两端实际 API/transport 测试、`tests/host/nativeUi.test.ts`、`tests/lib/openExternal.test.ts`；独立版 command-contract 在 P 不存在，不能填写不存在的同名路径。允许核心消费这些已有稳定 API 后停止向其宿主 SDK 实现递归；不能把普通 barrel 标 port，也不能用允许 client 的规则放行 shared 直接引用其 Tauri 实现。其余无法解析的项目内 import 报错，node_modules 外部依赖按禁止包规则检查。

Rust roots 仅 `services/core_runtime`；禁止模块为 `crate::app_state`、`crate::saas`、`crate::runtime`、`crate::desktop`、`crate::server`、`crate::terminal_manager`、`crate::services::web_service` 和 `tauri`。注释/字符串需排除；这仍仅是有范围的声明/文本边界检查，不是完整 Rust 语义证明，以 B 的编译测试补足。

- [ ] **RED：** fixture 覆盖直接 import、export * barrel、tsconfig alias、import type、字面量/计算型 import()、禁止包子路径、合法 client port、假 port 无 reason/contractTest、Rust 注释误报与实际 forbidden use。断言 forbidden-dependency issue 附完整链 `shared -> barrel -> host`；合法 leaf 不报。
- [ ] **运行 RED：** `node --test scripts/shared-core/boundaries.test.mjs`。
- [ ] **实现：** 引用项目已有 typescript 包的解析器；不装新库，不执行被检查源码；realpath 越界保护复用 C1。端口例外两仓显式列出并检查目标/契约测试文件存在，不能吞掉解析失败。
- [ ] **GREEN/checkpoint：** fixture tests + 两端真实新共享目录检查；若发现现有业务页面间接带进 host，先移到相应 composition 或缩到准确的 adapter leaf 并说明，不加 `src/**` 例外。

## C3：真实分类、CLI、本地命令与维护手册

**Files:** 两端 cli.mjs、config/shared-core.json、package.json、docs/shared-core-sync.md；C1/C2 tests 增加 CLI 用例。两仓 `docs/validation/2026-12-05-shared-core-host-boundaries.md` 保存相同对照输入证据（S 另有阶段记录；manifest 的 validation 指向该路径），不把证据文件自身列入被其哈希覆盖的集合。

**Interfaces/CLI：**

```text
node scripts/shared-core/cli.mjs --mode local --root . [--format json]
node scripts/shared-core/cli.mjs --mode pair --root . --peer <显式路径> [--format json]
```

成功退出 0；schema/参数/缺 peer/内容/边界失败退出 1，JSON 时 stdout 只写 CheckResult，不混日志。`--mode` 必填、local 禁止 --peer，未知参数拒绝。不提供 --fix/--accept/--update-baseline。package scripts 添加 `shared-core:check`（local）、`shared-core:pair`（pair，用户补 --peer）、`shared-core:test`（显式列三份 test.mjs，不靠 Windows shell glob）。

- [ ] **RED CLI：** spawn Node 子进程确认退出码/JSON mode、缺 --peer 失败、不自动降级、本地输出 peerChecked=false、路径带空格可用。shared baseline 单改为另一个 hash 但 peer 未改时 pair 必须失败；两边同时恶意改 manifest/文件不是工具能自动证明的审查问题，手册明确需 code review 和行为证据。
- [ ] **实现真实分类：**
  - shared：A 实际一致的契约/renderer/导航状态/页面工厂/settings updater/transport types、B 实际一致的 core_runtime 模块、相关公共测试及 C 工具。逐文件确认，不能只按目录一键认定。
  - host-adapter：两端 App、ApplicationEntry、main、AppLayout 外壳、src/host 下文件、S SaaS 贡献、transport/nativeUi/openExternal 具体实现、proxy service、event_bridge、core_runtime_host、desktop/server/plugin runtime 入口。单端文件用 null，不为另一端创建占位。
  - pending：SettingsScreen 和确有不同且本次未收敛的功能页面/PII 服务。给出原因及后续条件，不把第 9 节候选修复自动拉入任务。
  - coverage：新共享目录、新宿主目录及所列既有文件；范围内新建文件未登记则失败。manifest 单独做契约比较，不列自身 hash。
- [ ] **写入经审查基线：** 用 A/B 验收后的实际内容手工维护 manifest（不是执行接受命令）；记录双方 HEAD+dirty+每文件 hash 和验证证据。双仓基线证据不要求最终提交引用自身，沿用设计的输入快照语义。
- [ ] **GREEN：** 两仓 `pnpm shared-core:test`、`pnpm shared-core:check`；从 S 与 P 各运行一次 `pnpm shared-core:pair --peer <另一仓库>`，要求 status=pair-ok、peerChecked=true，counts 与实际清单一致。反向执行应是同一结果，不自动修改任一文件。
- [ ] **维护手册：** 说明双向择优、改公共代码后两端测试/对照/显式基线更新、adapter/pending 如何审查、单仓 CI 的局限、参数示例不写本机盘符。package 的本地入口已完成不等于远端 workflow 已接入；本阶段不改 .github/workflows。
- [ ] **总体验收 checkpoint：** 对照总计划覆盖表，检查 A/B/C 产品 diff、S 前序未涉及文件的哈希、P 变化范围；所有必需验证真实完成才报告完成。保留 pending 的业务差异和未验平台，不提交/推送/发布。
