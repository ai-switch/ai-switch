-- Host effects are audited as metadata only. No credential, request body or
-- original sensitive value is ever stored here.
CREATE TABLE IF NOT EXISTS plugin_host_effects (
  id TEXT PRIMARY KEY,
  occurred_at TEXT NOT NULL,
  plugin_id TEXT NOT NULL,
  hook TEXT NOT NULL,
  action TEXT NOT NULL,
  allowed INTEGER NOT NULL,
  reason TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_plugin_host_effects_occurred_at
  ON plugin_host_effects (occurred_at DESC);
