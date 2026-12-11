import { getTransport, isDesktop } from "../lib/transport";

export type FrontendDiagnosticKind =
  | "root-render"
  | "screen-render"
  | "window-error"
  | "unhandled-rejection";

type WindowWithUiState = Window & {
  __AI_SWITCH_UI_GENERATION__?: unknown;
  __AI_SWITCH_UI_DOCUMENT_ID__?: string;
};

export type DocumentIdentity = { generation: number; documentId: string };

const DIAGNOSTIC_COMMAND_NAMES: Record<FrontendDiagnosticKind, string> = {
  "root-render": "root_render",
  "screen-render": "screen_render",
  "window-error": "window_error",
  "unhandled-rejection": "unhandled_rejection",
};

function uiWindow(): WindowWithUiState {
  return window as WindowWithUiState;
}

function randomUuid(): string {
  const cryptoObject = globalThis.crypto as Crypto & { randomUUID?: () => string } | undefined;
  if (cryptoObject?.randomUUID) return cryptoObject.randomUUID();
  // jsdom / older runtimes without randomUUID: deterministic-shaped fallback.
  // The value is only a local dedupe token and never persisted or logged.
  const bytes = new Uint8Array(16);
  if (cryptoObject?.getRandomValues) cryptoObject.getRandomValues(bytes);
  else for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function readGeneration(): number {
  const value = uiWindow().__AI_SWITCH_UI_GENERATION__;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 0xffff_ffff) {
    return 0;
  }
  return value;
}

let identity: DocumentIdentity | null = null;

/** One UUID per loaded document, published for the native document proof. */
export function getDocumentIdentity(): DocumentIdentity {
  if (identity) return identity;
  const documentId = randomUuid();
  identity = { generation: readGeneration(), documentId };
  uiWindow().__AI_SWITCH_UI_DOCUMENT_ID__ = documentId;
  return identity;
}

let readySent = false;
let readyInFlight: Promise<void> | null = null;

/** Notifies the native host once per document that the UI committed. */
export function notifyReadyOnce(): Promise<void> {
  if (!isDesktop()) return Promise.resolve();
  if (readySent) return Promise.resolve();
  if (readyInFlight) return readyInFlight;
  readySent = true;
  const { generation, documentId } = getDocumentIdentity();
  const task = getTransport()
    .call("desktop_frontend_ready", { generation, documentId })
    .then(() => undefined)
    .catch(() => undefined);
  readyInFlight = task;
  return task;
}

/** Reports a fixed diagnostic enum; no error text or URL ever crosses IPC. */
export function reportFrontendDiagnostic(kind: FrontendDiagnosticKind): void {
  if (!isDesktop()) return;
  const { generation } = getDocumentIdentity();
  const commandName = DIAGNOSTIC_COMMAND_NAMES[kind];
  void getTransport()
    .call("desktop_ui_diagnostic", { generation, kind: commandName })
    .catch(() => undefined);
}

/** Test-only reset for a fresh simulated document load. */
export function __resetDocumentForTests(): void {
  identity = null;
  readySent = false;
  readyInFlight = null;
  delete uiWindow().__AI_SWITCH_UI_DOCUMENT_ID__;
}
