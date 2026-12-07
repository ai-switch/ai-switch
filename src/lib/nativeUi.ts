import { open, save } from "@tauri-apps/plugin-dialog";
import type { OpenDialogOptions, SaveDialogOptions, WindowTopBounds } from "../app/hostUiTypes";
export function openFileDialog(options: OpenDialogOptions): Promise<string | string[] | null> { return open(options); }
export function saveFileDialog(options: SaveDialogOptions): Promise<string | null> { return save(options); }
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./transport/detect";
export async function getWindowTopBounds(): Promise<WindowTopBounds | null> {
  if (!isTauriRuntime()) return null;
  const internals = (window as typeof window & { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__;
  const label = internals?.metadata?.currentWindow?.label ?? "main";
  const [position, monitor] = await Promise.all([
    invoke<{ y: number }>("plugin:window|outer_position", { label }),
    invoke<{position?: {y?:number}; workArea?: {position?: {y?:number}}} | null>("plugin:window|current_monitor"),
  ]);
  return {y:position.y,monitorTop:monitor?.workArea?.position?.y ?? monitor?.position?.y ?? 0};
}
