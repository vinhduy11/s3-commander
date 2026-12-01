// Pure helpers for Local paths on macOS, Linux and Windows. A path is Windows style when it starts
// with a drive ("C:\", "C:/" or "C:"); everything else is Unix style. UNC paths are not supported.

const DRIVE_START = /^[A-Za-z]:(?:[\\/]|$)/;
const DRIVE_ROOT = /^[A-Za-z]:[\\/]?$/;
const ANY_SEPARATOR = /[\\/]/;

export const isWindowsPath = (path: string): boolean => DRIVE_START.test(path);
export const splitLocal = (path: string): string[] => path.split(isWindowsPath(path) ? ANY_SEPARATOR : "/");
export const isLocalRoot = (path: string): boolean => path === "" || path === "/" || DRIVE_ROOT.test(path);

const separatorOf = (path: string) => (isWindowsPath(path) ? "\\" : "/");
const lastCut = (path: string) => (isWindowsPath(path) ? Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) : path.lastIndexOf("/"));

export function joinLocal(dir: string, name: string): string {
  const separator = separatorOf(dir);
  return dir.endsWith(separator) ? `${dir}${name}` : `${dir}${separator}${name}`;
}

/** Folder above `path` plus the name of the folder left; null at a root. */
export function parentLocal(path: string): { path: string; focusName: string } | null {
  if (isLocalRoot(path)) return null;
  const trimmed = path.replace(/[\\/]+$/, "");
  const cut = lastCut(trimmed);
  const focusName = trimmed.slice(cut + 1);
  const parent = trimmed.slice(0, cut);
  if (isWindowsPath(trimmed)) return { path: DRIVE_ROOT.test(parent) ? `${parent.slice(0, 2)}\\` : parent, focusName };
  return { path: cut <= 0 ? "/" : parent, focusName };
}

/** The folder of a file path. */
export const dirName = (path: string): string => parentLocal(path)?.path ?? path;
/** The last segment of a path. */
export const baseName = (path: string): string => path.slice(lastCut(path) + 1);
