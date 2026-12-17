// Each event is a fresh synchronous call. The host owns the network and key.
function providerStep(event, ctx) {
  if (ctx.handler !== "wallet") return { type: "error", code: "unsupported" };
  if (event.type === "start") return { type: "request", template_id: "balance" };
  const missing = { type: "error", code: "no_data" };
  const rows = event.data && event.data.balance_infos;
  if (event.template_id !== "balance" || !Array.isArray(rows)) return missing;
  const currency = event.settings.currency;
  const matches = currency ? rows.filter(row => row && row.currency === currency) : rows;
  if (matches.length !== 1 || !matches[0]) return missing;
  const { currency: unit, total_balance: raw } = matches[0];
  if (!["CNY", "USD"].includes(unit) || typeof raw !== "string" ||
      !/^-?[0-9]+(?:\.[0-9]+)?$/.test(raw) || !Number.isFinite(Number(raw))) return missing;
  return { type: "done", value: { remaining: Number(raw), unit, account_level: true } };
}
