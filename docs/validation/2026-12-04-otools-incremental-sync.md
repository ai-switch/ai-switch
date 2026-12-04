# OT v0.6.4–v0.6.6 增量同步验收

日期：2026-12-04

## 精确范围

- OT 只读源：`d2133d9a308586bc6307f7402f4c35c707009fe6..c97a843281250bd7edab947af1bf13d0fc2c9b3e`；本批开始时源 main 与远端 HEAD 已核实相同。
- 目标：`main` / `2abed58a5018765d2ec72df83e69adb647e3d0a8` 加本批前既有未提交成果。未切分支、未提交、未推送、未改版本或发布元数据。
- 设计与计划：`docs/superpowers/specs/2026-12-04-otools-incremental-sync-design.md`、`docs/superpowers/plans/2026-12-04-otools-incremental-sync.md`。

## 已落地内容

1. **Gemini CLI**：写入 API Key 和模型目录；去掉模型命名空间，维护当前模型，清理旧托管项而保留用户配置；默认身份头只补缺失值；增加 UA 预设。自审新增全新配置回归，修复非空模型目录被清理的边界问题。
2. **DeepSeek Harness CLI**：一次写入 legacy、ACP 自有文件和 web profile；桌面版仍单独写 desktop profile。Companion 对 setup 隐藏，已有目标 seed 补全，自定义 legacy 路径只影响相应 legacy/ACP 文件，不重定向 web/desktop。
3. **请求日志**：新增独立页面和导航、逐条详情、协议转换、缓存命中率、TTFT/TPS 与接入方式；采用最新表头/行 grid 对齐修复。默认隐藏未经过网关的直连会话，可显式显示；支持智能体和稳定账号筛选。
4. **后端一致性**：桌面命令与 Web 分发共用核心；合并数据后先筛选 session/client，再构建账号选项，再筛账号，最后汇总/分组/分页。同名账号按稳定 ID 区分，删除/缺失账号有名称或未分配回退。旧统计调用默认仍包含全部会话。
5. **独立版能力保留**：统计页不再内嵌逐条日志，提供前往日志入口；CSV 全窗口安全导出、额度概览、显式本机订阅导入和模型定价仍在。未替换已有脱敏审计页，未把 SaaS 集成重新混入通用实现，未覆盖独立版 CSV、speed 或持久化 success 差异。

## 验证

| 检查 | 结果 |
| --- | --- |
| Gemini/DeepSeek/route-config 聚焦 | 222 通过 |
| target seed 与 registry 一致性 | 3 通过 |
| 日志/统计/API/导航前端聚焦 | 首轮 59 通过，含 CSV/额度/订阅；审查修复后日志 18 通过 |
| 后端 usage_overview 聚焦 | 最终 49 通过，含分页前筛选、同名账号与未知客户端 |
| `pnpm typecheck` | 通过 |
| `pnpm test:run` | 130 个测试文件、1358 项通过 |
| `pnpm build` | 通过；保留现有 OCR 依赖的 Vite externalization/eval 警告 |
| `pnpm rust:check` | 通过，现有编译警告未全仓清理 |
| `pnpm rust:test` | 2558 通过、13 忽略、0 失败；main/doc-tests 通过 |
| `pnpm server:check` | 通过（相同 AI 通道） |
| 最终 fresh-context 审查 | 2 项 Important 已 RED→GREEN 修复并全量复验；无剩余阻断项或待办 Minor |

**本批验收结论：冻结增量已完成并通过最终验证；不代表原同步计划全部完成。**

所有 Rust 命令均以 `CARGO_TARGET_DIR=target-codex` 选择本机既定 AI 通道；未创建第三套 target。增量外 29 个既有 tracked 脏文件已经与本批初始状态逐项核对，未修改。证据保存在 `.superpowers/sdd/2026-12-04-otools-incremental-sync/`；新 Rust 代码只定向格式化，没有全仓格式化。

## 最终审查修复

- **默认窗口中的详情入口可达性**：独立版有侧栏，视口进入 lg 时日志实际容器仍可能不足 932px。日志表格现有独立的可键盘聚焦横向滚动区，大屏内容最小宽度 940px，表头和数据行同轨；移动端仍换行，分页控制不随表格横向滚动。新增结构与交互回归 RED→GREEN。
- **未知来源不再被误归入 CLI**：代理记录的未知/缺失客户端身份不按上游 provider 猜测为 Codex/Claude；只有 session-only 直连会话允许 provider 回退。回归覆盖无 metadata、空对象、unknown、坏 JSON 及 matched/proxy-only；全部智能体视图仍保留未知流量。
- 无 Critical、Minor 或 Declined-to-judge。修复后已重新执行完整前后端与双构建模式验证，最终结果见上表。

## 执行裁定与仍未开始的范围

- 沿用已批准的方案 A，不重新讨论 A/B/C；只合并冻结增量，不顺带补更早的其它差距。代价：旧计划的剩余功能仍待办。
- 请求日志沿用独立版原有七种时间预设；不搬入源仓增量前的 custom/until 缺口，因为目标 overview 核心未接该结束边界，直接照抄会产生假时间范围。代价：自定义范围仍属于后续功能差距。
- 原脚本计划 Task 4 已在前一批验收，本次没有重做其实现；Task 5（真实内置脚本端到端）、OAuth、Gateway/Settings、Traffic 后续计划均未启动。本批完成不代表整个旧同步计划全部完成，历史“全部完成再提交”的条件尚未满足。
