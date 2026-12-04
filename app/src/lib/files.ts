// Choosing files on this computer for the game database's export and
// import, and a board's analysis file: the system's Save and Open dialogs in the app
// (tauri-plugin-dialog). The browser preview has none, so there
// `nativeFiles` is false and the panel asks for a path instead.
/** Whether the system's file dialogs are there (the app, not the
 * browser preview). The lobby, which uses them, is never docked. */
export const nativeFiles = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export interface FileFilter {
  name: string;
  extensions: string[];
}

/** The game database files, record files and analysis files the import takes. */
export const IMPORT_FILTERS: FileFilter[] = [
  { name: 'Game databases, records and analysis', extensions: ['db', 'sqlite', 'txt', 'pgn', 'aei', 'json'] },
  { name: 'Game databases', extensions: ['db', 'sqlite'] },
  { name: 'Game records', extensions: ['txt', 'pgn', 'aei'] },
  { name: 'Analysis files', extensions: ['json'] },
  { name: 'All files', extensions: ['*'] },
];

export const EXPORT_FILTERS: FileFilter[] = [{ name: 'Game database', extensions: ['db'] }];

export const ANALYSIS_FILTERS: FileFilter[] = [{ name: 'Analysis file', extensions: ['json'] }];

/** A path to save to, from the Save dialog; null when cancelled. */
export async function chooseSavePath(defaultPath: string, filters: FileFilter[]): Promise<string | null> {
  const { save } = await import('@tauri-apps/plugin-dialog');
  return await save({ defaultPath, filters });
}

/** A file to open, from the Open dialog; null when cancelled. */
export async function chooseOpenPath(filters: FileFilter[]): Promise<string | null> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({ multiple: false, directory: false, filters });
  return typeof picked === 'string' ? picked : null;
}

function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
}

/** A file name for an export: `games-<what>-<YYYY-MM-DD>.db`. */
export function exportName(what: string, now = new Date()): string {
  return `games-${slug(what) || 'export'}-${now.toISOString().slice(0, 10)}.db`;
}

/** A file name for a board's analysis file: `analysis-<source>-<YYYY-MM-DD>.json`. */
export function analysisFileName(source: string, now = new Date()): string {
  return `analysis-${slug(source) || 'export'}-${now.toISOString().slice(0, 10)}.json`;
}

/** Hands `text` to the browser as a download named `name` (the browser
 * preview, which has no Save dialog). */
export function download(name: string, text: string, type = 'application/json') {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
