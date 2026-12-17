// Every step runs in a fresh QuickJS context. Only the host performs I/O.
function amount(raw) {
  if (typeof raw === 'string' && /^-?\d+(?:\.\d+)?$/.test(raw)) raw = Number(raw);
  return Number.isFinite(raw) ? raw : null;
}

function spending(usage, unit) {
  const notes = [];
  const today = usage.today || {};
  const cost = amount(today.actual_cost ?? today.cost);
  const requests = amount(today.requests);
  const tokens = amount(today.total_tokens);
  const details = [];
  if (cost !== null && cost >= 0) details.push(`${cost} ${unit}`);
  if (Number.isSafeInteger(requests) && requests >= 0) details.push(`${requests} 次请求`);
  if (Number.isSafeInteger(tokens) && tokens >= 0) details.push(`${tokens} tokens`);
  if (details.length) notes.push(`今日消费 ${details.join(' · ')}`);
  const total = usage.total || {};
  const spent = amount(total.actual_cost ?? total.cost);
  if (spent !== null && spent >= 0) notes.push(`累计消费 ${spent} ${unit}`);
  return notes;
}

function wallet(data) {
  if (data.isValid !== undefined && data.isValid !== true) return null;
  const quota = data.quota || {};
  const limit = amount(quota.limit);
  // A capped key may coexist with a funded wallet. Do not report the wallet
  // as the key's spendable amount, even when its own quota is exhausted.
  const capped = data.mode === 'quota_limited' || limit > 0 || quota.remaining != null;
  const unit = capped ? quota.unit ?? data.unit : data.unit;
  if (capped && quota.remaining == null && data.unit != null && data.unit !== unit) return null;
  const raw = capped ? quota.remaining ?? data.remaining : data.balance ?? data.remaining;
  const remaining = amount(raw);
  if (remaining === null || typeof unit !== 'string' || !/^[A-Z]{3}$/.test(unit)) return null;
  const account_level = !capped && (data.balance != null || data.mode === 'unrestricted');
  const reading = { remaining, unit, account_level };
  if (capped) {
    const used = amount(quota.used);
    if (limit > 0) reading.limit = limit;
    if (used !== null && used >= 0) reading.used = used;
  }
  // Only report amounts in a consistent unit. Never infer a wallet limit from spending.
  if (data.usage && (data.unit == null || data.unit === unit)) {
    const notes = spending(data.usage, unit);
    if (notes.length) reading.notes = notes;
  }
  return reading;
}

function models(data) {
  if (!Array.isArray(data.data)) return null;
  const ids = new Set();
  for (const row of data.data) {
    const id = row && row.id;
    if (typeof id === 'string' && /^[a-z0-9][a-z0-9._:@/+\-]{0,255}$/i.test(id) && !/^gpt-image/i.test(id)) {
      ids.add(id);
    }
  }
  return ids.size ? Array.from(ids, id => ({ id })) : null;
}

function providerStep(event, ctx) {
  const handler = ctx.handler;
  if (handler !== 'wallet' && handler !== 'models') return { type: 'error', code: 'unsupported' };
  if (event.type === 'start') return { type: 'request', template_id: handler };
  const missing = { type: 'error', code: 'no_data' };
  if (event.type !== 'response' || event.template_id !== handler || !event.data) return missing;
  const value = handler === 'wallet' ? wallet(event.data) : models(event.data);
  return value ? { type: 'done', value } : missing;
}
