import type { RegisteredProvider } from "../../lib/api/types";
import {
  balanceDriverOptions, balanceFeature, emptyRelayBalancePanelAccount,
  type RelayBalanceFormState, type RelayBalancePanelAccount,
} from "../../lib/relayBalanceForm";

export function BalanceDriverField({
  provider,
  allowCustom = true,
  fieldClass,
  idPrefix,
  labelClass,
  onChange,
  onPanelAccountChange,
  panelAccount,
  value,
}: {
  provider?: RegisteredProvider;
  allowCustom?: boolean;
  fieldClass: string;
  idPrefix: string;
  labelClass: string;
  onChange: (next: RelayBalanceFormState) => void;
  onPanelAccountChange: (next: RelayBalancePanelAccount) => void;
  panelAccount: RelayBalancePanelAccount;
  value: RelayBalanceFormState;
}) {
  const options = balanceDriverOptions(provider, allowCustom);
  const feature = balanceFeature(provider);
  const recommended = options.find(o => o.value === feature?.recommended);
  const active = options.find(o => o.value === value.provider);
  const select = (next: (typeof options)[number]["value"]) => {
    if (next === value.provider) return;
    // Turning a driver off does not revoke its own stored details. Only the
    // same implementation may restore them; other panels start blank.
    const previous = value.provider === "none" ? value.disabledProvider : value.provider;
    if (next !== "none" && next !== previous) onPanelAccountChange(emptyRelayBalancePanelAccount);
    const disabledProvider = next === "none" && previous !== "unavailable" ? previous : undefined;
    onChange({ ...value, provider: next, disabledProvider, unavailableId: undefined,
      pluginSettings: next === "none" || next === previous ? value.pluginSettings : undefined });
  };
  return (
    <fieldset className="grid gap-1.5">
      <legend className="text-[12px] font-semibold text-stone-600">中转站余额查询</legend>
      {recommended && <p className="mt-1 text-xs text-stone-600">
        {provider?.label} 推荐 {recommended.label}。仅对当前账号生效。
      </p>}
      {value.provider === "unavailable" && <p role="status" className="break-all text-xs text-amber-700">
        余额驱动不可用：{value.unavailableId}。已保留设置，可恢复插件或改选查询方式。
      </p>}
      <div className="mt-1 flex flex-wrap gap-1 rounded-lg bg-stone-100 p-1">
        {options.map((option) => {
          const selected = value.provider === option.value;
          return (
            <button
              aria-label={`${idPrefix} 余额查询 ${option.label}`}
              aria-pressed={selected}
              className={`min-h-9 flex-auto cursor-pointer whitespace-nowrap rounded-md px-1 text-[12px] font-semibold motion-control focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 ${
                selected ? "bg-white text-stone-950 shadow-sm" : "text-stone-600 hover:text-stone-900"
              }`}
              key={option.value}
              onClick={() => select(option.value)}
              title={option.hint}
              type="button"
            >
              {option.label}
            </button>
          );
        })}
      </div>
      {active && <p className="text-[11px] text-stone-500">{active.hint}</p>}
      {active && feature && value.provider === `${provider?.id}:${feature.id}` && <>
        <p className="text-xs text-stone-600">保存后在此账号的供应商功能中核对并授权。选择驱动不会发起请求。</p>
        {Object.entries(feature.setting_choices ?? {}).map(([name, choices]) => (
          <label key={name} className={labelClass}>{name}
            <select className={fieldClass} value={String(value.pluginSettings?.[name] ?? "")}
              onChange={event => {
                const pluginSettings = { ...value.pluginSettings };
                if (event.target.value) pluginSettings[name] = event.target.value;
                else delete pluginSettings[name];
                onChange({ ...value, pluginSettings });
              }}>
              <option value="">默认</option>
              {choices.map(choice => <option key={choice}>{choice}</option>)}
            </select>
          </label>
        ))}
      </>}
      {value.provider === "ai-switch-saas" ? (
        <label className={labelClass}>
          SaaS 账户安全密钥
          <input
            aria-label={`${idPrefix} 余额查询 SaaS 账户安全密钥`}
            autoComplete="off"
            className={fieldClass}
            onChange={(event) =>
              onPanelAccountChange({ ...panelAccount, accessToken: event.target.value })
            }
            placeholder="sk-saas-account-…"
            value={panelAccount.accessToken}
          />
          <span className="text-[11px] font-medium text-stone-500">
            在 SaaS 用户站点「个人信息 → 账户查询安全密钥」创建；服务端只保存摘要，明文仅显示一次。
          </span>
        </label>
      ) : null}
      {value.provider === "new_api" ? (
        <div className="grid gap-2">
          <label className={labelClass}>
            面板访问令牌
            <input
              aria-label={`${idPrefix} 余额查询面板访问令牌`}
              autoComplete="off"
              className={fieldClass}
              onChange={(event) =>
                onPanelAccountChange({ ...panelAccount, accessToken: event.target.value })
              }
              placeholder="可选，面板 个人设置 → 安全设置 → 系统访问令牌"
              value={panelAccount.accessToken}
            />
            <span className="text-[11px] font-medium text-stone-500">
              new-api
              面板常把令牌设成「无限额度」，令牌级接口就只有已用、没有剩余，徽标只能显示「不限」。填上面板账户的访问令牌后改查账户剩余额度——那才是真正会用完的钱。同一面板下的多个账号会显示同一个数。
            </span>
          </label>
          <label className={labelClass}>
            面板用户 ID
            <input
              aria-label={`${idPrefix} 余额查询面板用户 ID`}
              autoComplete="off"
              className={fieldClass}
              inputMode="numeric"
              // The panel parses it with strconv.Atoi, so anything but digits is a
              // 401 waiting to happen.
              onChange={(event) =>
                onPanelAccountChange({
                  ...panelAccount,
                  userId: event.target.value.replace(/\D/g, ""),
                })
              }
              placeholder="例如 114514"
              value={panelAccount.userId}
            />
            <span className="text-[11px] font-medium text-stone-500">
              现有稳定版 new-api 都要求随访问令牌一起发送这个 ID，和令牌在同一个页面能看到；只有很新的版本可以不填。
            </span>
          </label>
        </div>
      ) : null}
      {value.provider === "custom" && allowCustom ? (
        <div className="grid gap-2">
          <label className={labelClass}>
            请求 URL
            <input
              aria-label={`${idPrefix} 余额查询请求 URL`}
              className={fieldClass}
              onChange={(event) => onChange({ ...value, endpoint: event.target.value })}
              placeholder="https://panel.example.com/api/billing"
              value={value.endpoint}
            />
          </label>
          <div className="grid gap-2 sm:grid-cols-2">
            <label className={labelClass}>
              剩余额度路径
              <input
                aria-label={`${idPrefix} 余额查询剩余额度路径`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, remainingPath: event.target.value })}
                placeholder="data.total_available"
                value={value.remainingPath}
              />
            </label>
            <label className={labelClass}>
              已用额度路径
              <input
                aria-label={`${idPrefix} 余额查询已用额度路径`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, usedPath: event.target.value })}
                placeholder="可选，如 data.total_used"
                value={value.usedPath}
              />
            </label>
            <label className={labelClass}>
              总额度路径
              <input
                aria-label={`${idPrefix} 余额查询总额度路径`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, limitPath: event.target.value })}
                placeholder="可选，如 data.total_granted"
                value={value.limitPath}
              />
            </label>
            <label className={labelClass}>
              套餐名路径
              <input
                aria-label={`${idPrefix} 余额查询套餐名路径`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, planPath: event.target.value })}
                placeholder="可选，如 data.group"
                value={value.planPath}
              />
            </label>
            <label className={labelClass}>
              单位
              <input
                aria-label={`${idPrefix} 余额查询单位`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, unit: event.target.value })}
                placeholder="留空按 USD"
                value={value.unit}
              />
            </label>
            <label className={labelClass}>
              换算除数
              <input
                aria-label={`${idPrefix} 余额查询换算除数`}
                className={fieldClass}
                onChange={(event) => onChange({ ...value, divisor: event.target.value })}
                placeholder="留空按 1；new-api 类面板常见 500000"
                value={value.divisor}
              />
            </label>
          </div>
        </div>
      ) : null}
    </fieldset>
  );
}
