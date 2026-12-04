// Port of inline_remote_image_urls_in_body in route_proxy_service.rs
// Network fetch is a restricted host capability available to all plugins.
"use strict";
var MAX_COUNT = 16;

function isRemote(url) {
  if (typeof url !== "string") return false;
  var trimmed = url.trim();
  return trimmed.indexOf("http://") === 0 || trimmed.indexOf("https://") === 0;
}

function collect(value, out) {
  // Keep the host's bounded JS stack available for ordinary image requests.
  var pending = [value];
  while (pending.length > 0) {
    var current = pending.pop();
    if (!current || typeof current !== "object") continue;
    if (!Array.isArray(current)) {
      var imageUrl = current.image_url;
      if (typeof imageUrl === "string" && isRemote(imageUrl)) {
        out.push(imageUrl.trim());
      } else if (imageUrl && typeof imageUrl === "object" && typeof imageUrl.url === "string" && isRemote(imageUrl.url)) {
        out.push(imageUrl.url.trim());
      }
    }
    var children = Array.isArray(current) ? current : Object.keys(current).map(function (key) { return current[key]; });
    for (var i = children.length - 1; i >= 0; i--) pending.push(children[i]);
  }
}

function replace(value, replacements) {
  var pending = [value];
  while (pending.length > 0) {
    var current = pending.pop();
    if (!current || typeof current !== "object") continue;
    if (!Array.isArray(current)) {
      var imageUrl = current.image_url;
      if (typeof imageUrl === "string" && replacements[imageUrl.trim()]) {
        current.image_url = replacements[imageUrl.trim()];
      } else if (imageUrl && typeof imageUrl === "object" && typeof imageUrl.url === "string" && replacements[imageUrl.url.trim()]) {
        imageUrl.url = replacements[imageUrl.url.trim()];
      }
    }
    var children = Array.isArray(current) ? current : Object.keys(current).map(function (key) { return current[key]; });
    for (var i = children.length - 1; i >= 0; i--) pending.push(children[i]);
  }
}

function onRequest(body, ctx) {
  if (!body || typeof body !== "object") return null;
  if (typeof __host !== "object" || typeof __host.fetchAsDataUrl !== "function") return null;
  var urls = [];
  collect(body, urls);
  urls.sort();
  var unique = [];
  urls.forEach(function (url) { if (unique.indexOf(url) < 0) unique.push(url); });
  unique = unique.slice(0, MAX_COUNT);
  var replacements = {};
  unique.forEach(function (url) {
    var data = __host.fetchAsDataUrl(url);
    if (typeof data === "string" && data !== "") replacements[url] = data;
  });
  if (Object.keys(replacements).length === 0) return null;
  replace(body, replacements);
  return body;
}
