import { invoke } from "@tauri-apps/api/core";

export type AboutInfo = { version: string; tauri_version: string; platform: string; config_dir: string; build: string };

export const aboutInfo = () => invoke<AboutInfo>("about_info");
/** Opens the app's data folder (profiles file, settings) in the file manager. */
export const openConfigDir = () => invoke<void>("open_config_dir");
