# ai-switch

[English](README-EN.md) | 简体中文

AI Switch 是一个用于切换 AI 供应商与官方账号的应用，有桌面端和自托管 Web 服务两种形态。

## 界面预览

截图基于当前界面，使用演示账号数据；实时路由图展示应用内置的模拟流量。

### 账号列表

![AI Switch 账号列表：账号分组、额度与路由状态](docs/screenshots/accounts.png)

### 实时路由

![AI Switch 实时路由：客户端、统一网关与算力池连线](docs/screenshots/live-routing.png)

## 基础能力

- Tauri 2 + React + TypeScript 桌面外壳
- 桌面端与 Web 端共用同一个 Rust 核心，只在传输层不同
- 独立二进制 `ai-switch-server`，供浏览器和移动端访问
- SQLite 基础表结构
- 账号、会话、终端与路由代理的完整流程
- 设置保存在 `~/.ai-switch/settings.json`
- Web 服务设置，HTTP 访问由访问令牌保护
- 通过本机 Tailscale Funnel 发布公网 HTTPS 入口，支持 README 所述的移动端配对

## 近期同步能力（otools-ai-switch v0.6.2 基线）

以下能力已同步到独立版；桌面端与独立 server 共用同一 Rust 服务，远端浏览器只能操作服务器所在主机上的文件与登录态。插件版 v0.6.3 增量另含：可配置余额/音效的流量模拟、Pi/Kimi Code/MiniMax Agent/AGY 配置写入、订阅模型按厂商分前缀、Trae IDE 手动接入指引。

- 用量速度统计、会话累计去重与全窗口 CSV 导出；按供应商的官方额度概览与订阅登录检测/显式导入。
- 可选隐私脱敏模型（下载校验、取消、删除与状态）；脱敏审计只保存占位符，不保存原文。
- 路由插件包与流水线契约、受限 host 能力白名单、effect 审计、失败规则与流量重放。
- 供应商/智能体接入组件、Claude Code `/model` 候选生成、分阶段 OAuth 草稿、Gemini 网关入站协议与客户端接入指引。

边界：外部 Tauri 应用插件与路由插件包是两套系统；新面板与部分后端接线仍保留独立版原入口，真实 OAuth/客户端写入需按后续适配完成。逐项验证记录见 `docs/validation/2026-12-01-otools-v0.6.2-sync.md`。

## 平台支持

| 平台 | 路由账号与 API 路由 | 原生配置写入 | 官方导入与额度 |
| --- | --- | --- | --- |
| Codex | 支持 | 支持 | 支持 |
| Claude Code | 支持 | 支持 | 上游账号流程允许的范围内支持 |
| Gemini CLI | 支持 | 支持 | 支持导入；不声称支持官方额度 |
| Grok | 支持 | 支持 | 上游账号流程允许的范围内支持 |
| OpenCode | 部分支持：API 账号必须显式提供 base URL 和接口格式 | 支持 | 不支持 |
| OpenClaw | 部分支持：API 账号必须显式提供 base URL 和接口格式 | 支持 | 不支持 |
| Hermes | 部分支持：API 账号必须显式提供 base URL 和接口格式 | 支持 | 不支持 |

后三个是 agent harness 而不是模型厂商，没有自己的官方登录态，所以官方账号导入、官方账号路由、deeplink 和额度查询对它们不存在 —— 这就是「部分支持」的全部含义。

原生配置写入采用安全直写：AI Switch 在变更前建立快照、原子写入、检测并发修改、支持带守卫的回滚。7 个平台各写自己的文件：Codex 的 `~/.codex/config.toml`、Claude Code / Gemini CLI / Grok 的 `settings.json`，以及 `~/.config/opencode/opencode.json`、`~/.openclaw/openclaw.json`、`~/.hermes/config.yaml` 里的 `ai-switch` 自定义 provider。

### 协议路由

Codex 和 Claude 的 API 路由账号可以选择 `openai`、`openai-responses`、`anthropic`、`gemini` 四种上游协议。Codex 本地入口仍使用 OpenAI Responses；Claude 本地入口仍使用 Anthropic Messages。AI Switch 会在本地入口协议和上游账号协议不一致时进行桥接转换。Gemini CLI 本地入口新增 Gemini 原生入站桥接：版本化模型路径中的模型参与路由，可经 Chat 中间表示转接到 OpenAI 方言上游；其他上游方言目前明确报错，不做静默降级。

## 开发

安装依赖：

```powershell
corepack enable
pnpm install
```

运行前端检查：

```powershell
pnpm typecheck
pnpm test:run
```

运行 Rust 检查：

```powershell
pnpm rust:check
pnpm rust:test
pnpm server:check
```

以开发模式运行桌面应用：

```powershell
pnpm tauri:dev
```

构建桌面前端和安装包：

```powershell
pnpm build
pnpm tauri:build
```

### 双仓共享代码检查

```sh
pnpm shared-core:test
pnpm shared-core:check
pnpm shared-core:pair --peer "../另一仓库"
```

两仓都安装依赖后，可从任一仓运行 `pair`，`--peer` 指向另一仓的本地 checkout。`check` 只验证当前仓是否符合记录的基线，不代表另一仓一致。需要机器可读输出时，用 `pnpm --silent shared-core:check --format json` 查看实测 HEAD、受管文件哈希和问题列表。

`config/shared-core.json` 区分必须同步的 `shared`、允许不同的 `host-adapter` 和待收敛的 `pending`，只检查清单声明的范围。文本只统一 CRLF/LF。前端检查会沿导入链检查宿主依赖；Rust 检查只检查清单列出的源码中的显式模块路径，不能替代两仓编译和测试。

修改公共代码时，先在两端验证行为，再一起审查并更新清单中的共享哈希和快照。`baselineEvidence` 是登记时的工作区快照，不是 Git 提交内容的证明。工具不会复制文件、自动更新基线或联网。

## 发布自动化

推送版本 tag 后，GitHub Actions 会自动构建并发布跨平台的 Release 资产。

必需的仓库 secret：

- `TAURI_SIGNING_PRIVATE_KEY`

可选的仓库 secret：

- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

创建并推送版本 tag：

```bash
git tag v0.4.2
git push origin v0.4.2
```

带 `-rc`、`-beta`、`-alpha` 的 tag 会作为预发布版发布，例如：

```bash
git tag v0.4.2-rc.1
git push origin v0.4.2-rc.1
```

tag 去掉 `v` 前缀后的版本号，必须与 `package.json` 和 `src-tauri/tauri.conf.json` 完全一致，包括预发布后缀。打 tag 的提交必须属于仓库的默认分支。

工作流会构建带签名的 Tauri 桌面安装包、`ai-switch-server`，以及供 GitHub Releases 使用的 `latest.json` 更新器清单。

### 包管理器

另一个工作流 `.github/workflows/package-managers.yml` 负责把**已经发布**的 Release 推给 Homebrew 和 WinGet。它由 `release: published` 触发，`workflow_dispatch` 接受一个 `tag` 参数，因此任何一个历史 Release 都能重新提交而不必重新构建。草稿和预发布版会被跳过。

两条链路都要往别的仓库里写东西，因此各需要一个 secret。缺 secret 不会让工作流失败，只会记一条 warning 并跳过对应的那条链路：

- `HOMEBREW_TAP_TOKEN` —— 对 tap 仓库（`HOMEBREW_TAP_REPO`，默认 `ai-switch/homebrew-ai-switch`）有 `contents: write` 权限的 PAT
- `WINGET_TOKEN` —— 带 `public_repo` scope 的 classic PAT，另外还需要在 `WINGET_FORK_USER` 下有一份 `microsoft/winget-pkgs` 的 fork

有两步是一次性的、无法自动化的：建好公开的 `homebrew-` 前缀 tap 仓库，以及手工把第一个 `Lingyun.AISwitch` 版本提交到 winget-pkgs —— 这个 action 只会给已经存在的包升版本。完整的准备步骤见[发布流程](https://ai-switch.github.io/ai-switch/dev/release)。

## Web 服务与服务器模式

桌面端和浏览器共用同一套 React 界面。桌面端走 Tauri IPC，浏览器模式走：

- `POST /api/:command`
- `GET /ws/events`
- 两个端点都需要令牌鉴权

### 从桌面端配置

1. 打开设置
2. 选择 **Web 服务**
3. 填写主机、服务端口和访问令牌
4. 点击**保存**，再按需要启动**共享服务端口**
5. 可选：在 **Web 服务** 里展开 **Tailscale 公网访问**，点**开启公网访问**（会引导登录，也可粘贴 auth key）

GUI 版和独立 server 版一样，Web 页面、SaaS（启用时）与算力池模型 API 共用一个监听端口。设置页只管理**共享服务端口**的监听地址、端口、TLS 和启停；算力池路由在算力池顶部管理。路由已启用但共享端口未运行时，算力池会显示启动按钮。桌面 dev 模式默认使用 `10086`，并使用独立的 `web-service-dev.json`，不会改动正式版配置；安装版和独立 server 的新配置默认使用服务端口 `19527`。旧独立算力池监听会在共享服务成功启动后收拢，不会并行保留第二套端口。

桌面端会记住算力池顶部的路由接入状态；应用启动时如果路由接入为开，会自动恢复共享端口，因此不再需要单独的 Web 服务自动启动选项。独立 server 与 Docker 的监听地址、端口、TLS 和进程启停始终由环境变量与进程管理器控制，浏览器端不能修改或启停；路由接入仍在算力池顶部管理。

共享服务的 HTTPS 在 **Web 服务 → TLS** 中配置，不使用旧的独立算力池 HTTPS 端口。修改地址、服务端口或 TLS 后请重启共享服务；若客户端仍指向旧地址，请重新执行“写入路由配置文件”。管理令牌、移动端令牌、算力池 Key 与 SaaS Key 的权限不会因端口共享而合并。路由接入关闭时，模型 API 返回 `route_proxy.access_disabled`，面板与健康检查不受影响。

桌面版默认绑定 `127.0.0.1:19527`，设置页也可选择 `0.0.0.0` 直接向局域网开放，无需启用 TLS。此时终端、凭据和技能/MCP 等全部 Web 命令都可通过明文 HTTP 调用，访问令牌是唯一保护，请只在可信网络中使用。独立 server 的非环回明文限制不变。

公网访问由**本机已安装的 Tailscale** 提供：AI Switch 不打包 Tailscale 组件，而是调用系统里的 `tailscale` 命令，用 Funnel 把共享端口发布成 `https://<机器名>.<tailnet>.ts.net`。使用前需要在这台机器上安装 Tailscale（[下载](https://tailscale.com/download)），并在 Tailscale 后台为 tailnet 启用 **MagicDNS**、**HTTPS 证书**，同时允许 Funnel 策略。地址是公开的 HTTPS，任何拿到链接的人都能打开登录页，访问令牌仍然是唯一的门槛，因此不要随意分享。登录可以点**开启公网访问**走浏览器授权，也可以在没有浏览器的机器上粘贴 Tailscale auth key（一次性使用，不落盘）。应用只清理自己建立的映射；如果你在 Tailscale 里手工配过 443，界面会提示冲突且不会改动它。

H5 和小程序客户端建议把公网 HTTPS 地址作为默认的跨端入口。H5 需要 CORS，小程序需要把域名加入合法请求域名列表。公网访问已启用时，可以生成一个短期、一次性的移动端配对二维码：它只包含 URL 和配对码，**不包含** Web 服务的长期令牌。扫码只是回填表单，移动端用户仍然可以手动输入或修改 URL 和令牌。

### 独立服务器

构建：

```powershell
pnpm build
pnpm server:build
```

运行：

```powershell
$env:AI_SWITCH_HOST = "127.0.0.1"
$env:AI_SWITCH_PORT = "19527"
$env:AI_SWITCH_TOKEN = [guid]::NewGuid().ToString()
$env:AI_SWITCH_STATIC_DIR = "$PWD\dist"
.\src-tauri\target\debug\ai-switch-server.exe
```

release 二进制路径：

```text
src-tauri/target/release/ai-switch-server.exe
```

可选的环境变量：

- `AI_SWITCH_HOST` 默认 `127.0.0.1`
- `AI_SWITCH_PORT` 默认 `19527`
- `AI_SWITCH_TOKEN` 访问 API 和 WebSocket 的必填令牌，至少 16 个字符；未设置时服务拒绝启动
- `AI_SWITCH_STATIC_DIR` 浏览器界面用的前端 `dist` 目录（只有你挪动过它才需要设置）

发布包 `ai-switch-server_<tag>_<platform>.zip` 里已经带了二进制和同级的 `web/` 目录，所以解压即用，不需要额外配置就能提供浏览器界面。安装版桌面端也会把同一套资源放在可执行文件旁边的 `web/` 下。

### 共享端口与 Linux 一键安装

独立服务器默认只监听 `19527`，面板与算力池共用此端口。`/api/*`、`/ws/*` 和面板页面使用 `AI_SWITCH_TOKEN`；`/models`、`/v1/*`、`/v1beta/*`、`/messages`、`/responses` 转发到算力池并使用独立的路由代理 API key。两套凭据都不会互相替代。

非环回地址默认禁止明文 HTTP。使用 Nginx 或 Caddy 在前端终止 HTTPS、反代到 `127.0.0.1:19527` 时，无需启用内置 TLS。确实需要可信网络内裸 HTTP 时才设置 `AI_SWITCH_ALLOW_INSECURE_HTTP=1`，这不会关闭任何 API 鉴权，也不适合直接暴露公网。

Linux x86_64 可以一键安装：

```bash
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/ai-switch/ai-switch/main/scripts/install-server.sh)"
```

安装器会创建 `ai-switch` 系统用户、安装到 `/opt/ai-switch`，持久化 `/etc/ai-switch/server.env`，并启用 systemd 服务；重复运行保留现有令牌和数据。它不会自动配置 Nginx、Certbot 或防火墙。

### Docker 一键启动 server 与 SaaS

Docker 镜像直接复用 GitHub Release 里已打包的 standalone server，不在本机编译 Rust，也不需要桌面 WebKitGTK。仓库配置 `DOCKERHUB_USERNAME` 和 `DOCKERHUB_TOKEN` Secrets 后，正式版本发布时 CI 会同步推送 `ijry/ai-switch` 的 `linux/amd64` 与 `linux/arm64` 镜像。默认会启动 Redis 作为日志队列、PostgreSQL 作为日志存储，并自动开启 SaaS：

```bash
docker compose -f deploy/docker-compose.yml up -d
```

容器内日志队列与存储默认使用 `redis://redis:6379` 和 `postgresql://ai_switch:change-me@postgres:5432/ai_switch_logs?sslmode=disable`，对应环境变量是 `SAAS_LOGS_REDIS_URL` 和 `SAAS_LOGS_POSTGRES_URL`。SaaS 设置只保存环境名引用，不在数据库里落库连接串。

若未配置 Docker Hub 凭据，CI 仍会验证双架构镜像构建，但跳过登录和推送并给出提示。实际构建错误仍会使任务失败；自定义发布地址可设置仓库变量 `DOCKERHUB_REPOSITORY`。镜像由独立的 `Docker` 工作流推送，不会把发版本身拖红；完整的镜像 tag、环境变量与持久化说明见[文档站的 Docker 部署](https://ai-switch.github.io/ai-switch/deploy/docker.html)。

常用覆盖参数：

- `AI_SWITCH_PORT`：宿主映射端口，默认 `19527`。
- `AI_SWITCH_DOCKER_IMAGE`：镜像地址，默认 `ijry/ai-switch:latest`；固定版本可用 `ijry/ai-switch:0.10.3` 或 `ijry/ai-switch:0.10`。
- `AI_SWITCH_TOKEN`：不设置时 entrypoint 会生成并打印一个容器本地令牌；跨重启请显式设置。
- `AI_SWITCH_SAAS_ENABLE`：默认 `1`，设为 `0` 只启动独立 server。
- `AI_SWITCH_SAAS_ACTIVATION_CODE`、`AI_SWITCH_SAAS_INSTANCE_ID`、`AI_SWITCH_SAAS_SITE_NAME`、`AI_SWITCH_SAAS_PUBLIC_BASE_URL`。
- `AI_SWITCH_SAAS_LOGS_QUEUE`、`AI_SWITCH_SAAS_LOGS_STORE`，默认分别为 `redis` 和 `postgres`。
- `AI_SWITCH_SAAS_LOGS_REDIS_URL_ENV`、`AI_SWITCH_SAAS_LOGS_POSTGRES_URL_ENV`，默认分别引用 `SAAS_LOGS_REDIS_URL` 和 `SAAS_LOGS_POSTGRES_URL`。

数据保存在 named volumes：`ai-switch-data`、`redis-data`、`postgres-data`。生产环境请替换默认 PostgreSQL 密码，并在前端反向代理处终止 HTTPS。

如需本地构造镜像，Dockerfile 也会下载并校验 Release 包，而不是编译源码：

```bash
docker build --build-arg AI_SWITCH_VERSION=v0.9.0 .
```

### 安全说明

- 每个 `/api/*` 和 `/ws/events` 请求都需要访问令牌
- Tailscale 登录是手动的，应用不会在启动时自动登录
- 即使走 Tailscale，Web 访问同样需要 AI Switch 自己的令牌
- 移动端配对会生成一个独立的移动端令牌；配对码只能用一次且会过期

## 洁净室边界（Clean-Room Boundary）

本项目可能研究相关工具的公开行为、公开文档和公开文件格式。

## 许可证

仓库默认采用根目录 LICENSE 中的 MIT License，但 SaaS 插件是独立许可范围：src/saas/ 与 src-tauri/src/saas/ 采用 GNU General Public License v3.0 only（GPL-3.0-only），分别以目录内的 LICENSE 为准。范围、分发注意事项及中英文说明见 docs/saas-license.md。

## 赞助

AI Switch 是完全开源、免费的项目。如果你觉得好用，欢迎用支付宝扫码赞助，每一笔都会用于持续的开发与服务器开销。

![支付宝收款码](docs-site/docs/public/sponsor-alipay.jpg)

### 赞助记录

| 日期 | 赞助人 | 方式 | 金额 | 留言 |
| --- | --- | --- | --- | --- |
| 2026-10-10 | xppp11_ | 支付宝 | ¥50 | — |

感谢每一位支持 AI Switch 的朋友！
