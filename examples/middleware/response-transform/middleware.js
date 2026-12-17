"use strict";

// Response hooks receive parsed JSON. Return null to leave unrelated responses unchanged.
function onResponse(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return null;
  if (!Object.prototype.hasOwnProperty.call(body, "debug")) return null;
  delete body.debug;
  return body;
}
