# OT v0.6.4–v0.6.6 增量同步设计

日期：2026-12-04

## 需求与已定方案

用户要求在恢复既有任务后，继续移植插件版的新提交。本增量沿用已批准的「方案 A 修正版」：共同功能采用 OT 行为基线，独立版专有能力保留，SaaS 接缝不混入通用实现；不重新选择保守叠加方案，也不另造协议。权威设计仍为 `2026-12-02-otools-sync-saas-decoupling-design.md`。

## 精确基线与边界

- 2026-12-04 经 `git ls-remote origin HEAD refs/heads/main` 核实 OT 本地与远端均为 `c97a843281250bd7edab947af1bf13d0fc2c9b3e`。
- 增量范围为 `d2133d9a308586bc6307f7402f4c35c707009fe6..c97a843281250bd7edab947af1bf13d0fc2c9b3e`；既有脚本计划的冻结基线不变。
- 目标 main 为 `2abed58a5018765d2ec72df83e69adb647e3d0a8` 加全部现有未提交成果。不得复位、整仓覆盖、全仓格式化或为本任务切换分支。
- 先完成已启动的 Task 4 验证；本增量不启动原计划 Task 5、OAuth、Gateway/Settings、Traffic 等后续任务。
- 不复制 OT 的版本号、Cargo.lock、plugin.json 或发布文档；不提交、推送、打 tag 或发布。

## 增量内容

1. `8ba6b5a`：Gemini CLI 写入 `GEMINI_API_KEY`、托管模型列表、去命名空间路径；上游补默认身份请求头并尊重客户端/显式插件头；增加 Gemini CLI UA 预设。保留独立版 Claude 模型槽逻辑和现有安全/账号逻辑，不顺带移植早于增量的缺口。
2. `1bd77b4`：DeepSeek Harness CLI 一次写入 legacy、ACP 自有文件及 web profile；Desktop 仍只写 desktop profile；companion target 登记到现有 target 体系，不新增存储。
3. `77bcd2f` + `4691764`：请求日志独立导航页、紧凑表格、协议转换/缓存率/TTFT/TPS/接入方式展示，智能体和稳定账号 ID 服务端筛选，直连会话默认隐藏；同时采用表头/行对齐修复。统计页不再内嵌完整日志，保留独立版 CSV、额度和订阅操作等现有能力。桌面命令与 Web handler 共用同一核心入口，老统计调用保持完整数据语义。

## 实现与验收

优先移植冻结提交中的真实源码和行为测试，再以窄适配器/参数适配独立版。对已有目标文件只合并相应增量；不覆盖前序脏文件。每组先执行能复现缺口的测试 RED，再做最小移植 GREEN。覆盖错误配置、托管模型清理、companion 隔离、筛选发生于分页前、同名账号隔离和导航。

Rust 验证仅选择 `CARGO_TARGET_DIR=target-codex`。完成后运行 typecheck、完整 Vitest、Rust check/test 及 diff check，记录实际结果与未完成事项。
