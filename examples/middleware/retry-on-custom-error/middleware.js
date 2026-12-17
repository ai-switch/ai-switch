"use strict";

function policy(config, ctx) {
  if (ctx && ctx.domain !== "request") return null;
  return {
    retry_count: config.retry_count,
    retry_interval_ms: config.retry_interval_ms,
    failover_enabled: config.failover_enabled
  };
}

function onFailure(event, ctx) {
  // Only decide before any response text was committed.
  if (event.phase !== "before_output") return null;
  var match = host.errors.match(ctx.config.rules || [], event);
  if (match.action !== "retry") return null;
  return { actions: [host.retry.request(match)] };
}
