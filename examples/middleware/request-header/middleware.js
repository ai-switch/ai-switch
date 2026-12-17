"use strict";

// Add a harmless marker only to requests that pass through the AI Switch proxy.
function onRequestHeaders(event) {
  return {
    value: {
      headers: {
        "x-ai-switch-example": "docs"
      }
    }
  };
}
