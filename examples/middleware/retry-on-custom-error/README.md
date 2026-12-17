# 自定义错误重试示例

**用途：** 仅在正文输出前，错误 `code` 精确等于 `TEMP_BUSY` 时提出一次容量类重试建议。策略默认最多额外重试 1 次、不换账号；宿主的终止条件、重试预算和协议限制优先于插件建议。

- 清单：[`plugin.json`](plugin.json)
- 脚本：[`middleware.js`](middleware.js)
- 安装与验证：按[快速开始](../../../docs/plugins/middleware.md)导入本文件夹，将插件放在「响应与异常 → 失败与中断」的恢复链中。用测试上游先返回 `TEMP_BUSY`、随后返回成功响应，确认仅发生一次额外请求。先停用同用途的内置重试或其他恢复插件，避免策略冲突。
- 自动校验：在仓库根目录运行 `pnpm middleware:docs:test`。
