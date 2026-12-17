# DeepSeek 账户余额示例

核对日期：2026-12-14。[余额接口](https://api-docs.deepseek.com/api/get-user-balance) · [地址和认证](https://api-docs.deepseek.com/)。非厂商官方插件。

安装本地文件夹并启用。当前账号使用 `api.deepseek.com`、有效的该服务 API Key，选择「DeepSeek 账户余额」，保存后核对目标和字段，再单独授权、手动查询。宿主以 Bearer 认证发送 `GET /user/balance`。示例测试仅使用虚构响应，不需要 API Key。

`total_balance` 是包含赠送金和充值金的账户可用总额，不是 Key 额度，不再相加两部分。`is_available` 是可用性标志，不是金额。仅一行时使用该行；多币种需显式选择 `currency`，不加总、不换汇。缺币种、重复币种、非法数值或认证失败都不会写成 0。
