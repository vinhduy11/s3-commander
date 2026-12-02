import type { AboutInfo } from "./about_api";

export const APP_NAME = "S3 Commander";
export const REPO_URL = "https://github.com/vinhduy11/s3-commander";

export const buildLine = (build: string) => `Build: ${build}`;

/** "Finder", "Explorer" or "file manager", from the platform label ("macOS aarch64"). */
export const fileManagerName = (platform: string): string =>
  platform.startsWith("macOS") ? "Finder" : platform.startsWith("Windows") ? "Explorer" : "file manager";

/** The facts of the dialog as plain text, for the clipboard (a bug report). */
export const aboutText = (info: AboutInfo): string =>
  [`${APP_NAME} ${info.version}`, buildLine(info.build), `Platform: ${info.platform}`, `Runtime: Tauri ${info.tauri_version}`, `Configuration: ${info.config_dir}`].join("\n");
