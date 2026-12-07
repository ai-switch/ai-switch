export type DialogFilter = { name: string; extensions: string[] };
export type OpenDialogOptions = {
  directory?: boolean; multiple?: boolean; title?: string;
  filters?: DialogFilter[]; defaultPath?: string;
};
export type SaveDialogOptions = { title?: string; filters?: DialogFilter[]; defaultPath?: string };
export type WindowTopBounds = { y: number; monitorTop: number };
