import type { CodexModelTestEndpoint } from "./codexModelTestEndpoint";
import { routeProxyApiEndpoint } from "./routeProxyEndpoint";

function windowsDoubleQuote(value: string) {
  return '"' + value.replace(/"/g, '""') + '"';
}

function shellSingleQuote(value: string) {
  return "'" + value.replace(/'/g, "'\"'\"'") + "'";
}

/// PowerShell's own single-quoted string: `''` is the literal escape, and the
/// content is never subject to the native-argument mangling below.
function powerShellSingleQuote(value: string) {
  return "'" + value.replace(/'/g, "''") + "'";
}

export type ModelTestCurlShell = "posix" | "powershell" | "cmd";

/// Builds the copy-paste connectivity probe for one shell.
///
/// The three forms are genuinely different, not cosmetic variants. Windows
/// PowerShell 5.1 — still what Win+X and the Start menu open on Windows 11 —
/// strips quotes out of arguments it hands to a native `.exe`, so BOTH the POSIX
/// form (`'{"a":1}'`) and the CMD form (`"{""a"":1}"`) arrive as `{a:1}` and the
/// gateway answers `invalid character 'a' looking for beginning of object key
/// string`. `--%` and backslash-escaping each fix 5.1 while breaking 7, so
/// neither is usable. Assigning the body to a PowerShell single-quoted variable
/// and piping it to `--data-binary '@-'` is the one shape verified to work on
/// both 5.1 and 7: stdin never passes through argument parsing at all.
export function gatewayProbeCommand(
  baseUrl: string,
  endpoint: CodexModelTestEndpoint,
  requestedModel: string,
  proxyKey: string,
  shell: ModelTestCurlShell,
) {
  const url = routeProxyApiEndpoint(baseUrl, endpoint);
  const prompt = "Reply with exactly: ai-switch-ok";
  const model = requestedModel.trim() || "gpt-5.5";
  const body = JSON.stringify(endpoint === "/responses"
    ? { model, input: prompt, temperature: 0, max_output_tokens: 16 }
    : { model, messages: [{ role: "user", content: prompt }], temperature: 0, max_tokens: 16 });
  const quote =
    shell === "cmd"
      ? windowsDoubleQuote
      : shell === "powershell"
        ? powerShellSingleQuote
        : shellSingleQuote;
  // Git Bash resolves plain `curl`; on Windows shells `curl` is a PowerShell
  // alias for Invoke-WebRequest, so the `.exe` suffix is required there.
  const program = shell === "posix" ? "curl" : "curl.exe";

  const request = [
    program + " " + quote(url),
    "-X POST",
    "-H " + quote("Content-Type: application/json"),
    "-H " + quote("Authorization: Bearer " + proxyKey),
    "-H " + quote("x-ai-switch-platform: codex"),
  ];

  if (shell === "powershell") {
    // $OutputEncoding governs how the pipe encodes text for the native command;
    // its default in 5.1 mangles non-ASCII bodies into `?`.
    return [
      "$OutputEncoding = [System.Text.UTF8Encoding]::new($false);",
      "$body = " + quote(body) + ";",
      "$body |",
      ...request,
      "--data-binary " + quote("@-"),
    ].join(" ");
  }

  return [...request, "--data-raw " + quote(body)].join(" ");
}
