// "About" button for the toolbar and the dialog it opens: icon, name and version, build, platform,
// runtime, the configuration folder, links, license. Escape and Close dismiss it.

import { openUrl } from "@tauri-apps/plugin-opener";
import { useState } from "react";
import appIcon from "../assets/app-icon.svg";
import { CopyIcon, InfoIcon } from "../icons";
import { copyText } from "../ops/clipboard";
import { Modal } from "../ops/modal";
import { showToast } from "../ops/toast";
import { aboutInfo, openConfigDir, type AboutInfo } from "./about_api";
import { aboutText, APP_NAME, buildLine, REPO_URL } from "./about_logic";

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

export function AboutButton() {
  const [info, setInfo] = useState<AboutInfo | null>(null);

  async function open() {
    try {
      setInfo(await aboutInfo());
    } catch (err) {
      showToast(String(err), false);
    }
  }

  return (
    <>
      <button type="button" aria-haspopup="dialog" onClick={() => void open()}><InfoIcon />About</button>
      {info && <AboutDialog info={info} onClose={() => setInfo(null)} />}
    </>
  );
}
