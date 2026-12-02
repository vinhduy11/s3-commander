// The About dialog: icon, name and version, build, platform, runtime, the configuration folder,
// links, license. Escape and Close dismiss it. Rendered once at the root so the native menu item
// "About S3 Commander" (macOS) can open it, also on the lock screen.

import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect } from "react";
import appIcon from "../assets/app-icon.svg";
import { CopyIcon } from "../icons";
import { copyText } from "../ops/clipboard";
import { Modal } from "../ops/modal";
import { showToast } from "../ops/toast";
import { openConfigDir, type AboutInfo } from "./about_api";
import { aboutText, APP_NAME, buildLine, REPO_URL } from "./about_logic";
import { useAboutStore } from "./about_store";

/** Sent by the Rust side when the native About menu item is chosen. */
export const ABOUT_EVENT = "about:open";

function AboutDialog({ info, onClose }: { info: AboutInfo; onClose: () => void }) {
  async function run(action: Promise<unknown>) {
    try {
      await action;
    } catch (err) {
      showToast(String(err), false);
    }
  }
  async function copy() {
    showToast((await copyText(aboutText(info))) ? "Copied the details" : "Could not copy", true);
  }
  return (
    <Modal title={`About ${APP_NAME}`} onCancel={onClose}>
      <div className="about">
        <img className="about-icon" src={appIcon} alt="" width={96} height={96} />
        <div className="about-body">
          <p className="about-name">{APP_NAME} {info.version}</p>
          <p>{buildLine(info.build)}</p>
          <p>A Total Commander-style dual-pane file manager for MinIO and any S3-compatible server.</p>
          <p className="about-facts">
            <span>Platform: {info.platform}</span>
            <span>Runtime: Tauri {info.tauri_version}</span>
            <span className="about-path" title={info.config_dir}>Configuration: {info.config_dir}</span>
          </p>
          <p className="about-links">
            <button type="button" className="link-button" onClick={() => void run(openConfigDir())}>Open Configuration Folder</button>
            <button type="button" className="link-button" onClick={() => void run(openUrl(REPO_URL))}>GitHub</button>
            <button type="button" className="link-button" onClick={() => void run(openUrl(`${REPO_URL}/issues`))}>Report an issue</button>
          </p>
          <p className="muted about-legal">Copyright © 2026 Duy Dinh Vinh<br />Licensed under the MIT License</p>
        </div>
      </div>
      <div className="about-foot">
        <button type="button" className="icon-btn" aria-label="Copy details" title="Copy details" onClick={() => void copy()}><CopyIcon /></button>
        <button type="button" className="primary" data-autofocus onClick={onClose}>Close</button>
      </div>
    </Modal>
  );
}

export function AboutHost() {
  const info = useAboutStore((state) => state.info);
  useEffect(() => {
    const attached = listen(ABOUT_EVENT, () => void useAboutStore.getState().open());
    return () => void attached.then((stop) => stop());
  }, []);
  return info ? <AboutDialog info={info} onClose={useAboutStore.getState().close} /> : null;
}
