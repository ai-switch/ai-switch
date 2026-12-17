// Runs after the host has converted a supported client request to Responses.
// No headers, host operations, persistent state or additional network calls.
function instructionText(item) {
  if (!item || (item.role !== 'system' && item.role !== 'developer')) return null;
  if (item.type && item.type !== 'message') return null;
  if (typeof item.content === 'string') return item.content;
  if (!Array.isArray(item.content)) return null;
  const lines = [];
  for (const part of item.content) {
    if (typeof part === 'string') lines.push(part);
    else if (part && typeof part.text === 'string' &&
             (!part.type || part.type === 'input_text' || part.type === 'text')) lines.push(part.text);
    else return null; // Never discard the non-text parts of a mixed message.
  }
  return lines.join('\n');
}

function userInput(text) {
  return [{ role: 'user', content: [{ type: 'input_text', text }] }];
}

function onRequest(body, ctx) {
  if (ctx.dialect !== 'openai-responses' ||
      !/^https:\/\/api\.xingchiapi\.com(?::443)?\/v1\/?$/i.test(ctx.base_url) ||
      !/^\/(?:v1\/)?(?:responses|chat\/completions|messages)\/?$/.test(ctx.path)) return null;
  if (!body || !(typeof body.input === 'string' || Array.isArray(body.input))) return null;
  if (!body.input.length) {
    // The Chat bridge has already lifted system-only messages into instructions.
    if (!Array.isArray(body.input) || !ctx.path.includes('/chat/completions') || body.previous_response_id ||
        typeof body.instructions !== 'string' || !body.instructions.trim()) return null;
    body.input = userInput(body.instructions);
    delete body.instructions;
  }

  // Stateless replay needs a full input each turn. Never invent missing history.
  body.store = false;
  delete body.previous_response_id;
  if (Array.isArray(body.input) && (body.instructions == null || typeof body.instructions === 'string')) {
    const instructions = [];
    const other = [];
    for (const item of body.input) {
      const text = instructionText(item);
      if (text && text.trim()) instructions.push(text);
      else other.push(item);
    }
    if (instructions.length) {
      const prompt = instructions.join('\n\n');
      if (other.length) {
        body.instructions = body.instructions ? body.instructions + '\n\n' + prompt : prompt;
        body.input = other;
      } else {
        // The gateway still needs an input. Keep any original instructions.
        body.input = userInput(prompt);
      }
    }
  }
  const reasoning = body.reasoning;
  if (/^gpt-/i.test(body.model) && reasoning && typeof reasoning === 'object' && !Array.isArray(reasoning)) {
    if (reasoning.effort === 'ultra') reasoning.effort = 'max';
    if (ctx.config.auto_summary === true && reasoning.summary === undefined) reasoning.summary = 'auto';
  }
  return body;
}
