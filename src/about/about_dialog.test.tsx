// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as aboutApi from "./about_api";
import * as clipboard from "../ops/clipboard";
import { AboutButton } from "./about_button";
import { AboutHost, ABOUT_EVENT } from "./about_dialog";
import { useAboutStore } from "./about_store";

vi.mock("./about_api");
vi.mock("../ops/clipboard");
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
const listeners: Record<string, () => void> = {};
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: () => void) => {
    listeners[name] = handler;
    return () => delete listeners[name];
  }),
}));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const info = { version: "1.2.3", tauri_version: "2.12.4", platform: "macOS aarch64", config_dir: "/data/app", build: "release" };
let host: HTMLDivElement;
let root: Root;
beforeEach(async () => {
  vi.resetAllMocks();
  vi.mocked(aboutApi.aboutInfo).mockResolvedValue(info);
  vi.mocked(aboutApi.openConfigDir).mockResolvedValue(undefined);
  vi.mocked(clipboard.copyText).mockResolvedValue(true);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  useAboutStore.getState().close();
  await act(async () => root.render(<><AboutButton /><AboutHost /></>));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const open = () => act(async () => host.querySelector<HTMLButtonElement>("button")!.click());
const press = (label: string) => act(async () => Array.from(document.querySelectorAll("button")).find((button) => button.textContent?.includes(label) || button.getAttribute("aria-label") === label)!.click());
const dialog = () => document.querySelector("[role=dialog]");

describe("About dialog", () => {
  it("opens from the native app menu (About S3 Commander) through the about event", async () => {
    await act(async () => listeners[ABOUT_EVENT]());
    expect(dialog()!.textContent).toContain("S3 Commander 1.2.3");
  });

  it("is closed until the About button is pressed", () => {
    expect(dialog()).toBeNull();
  });

  it("shows the name, version, build, platform, runtime, configuration folder and license", async () => {
    await open();
    const text = dialog()!.textContent!;
    for (const part of ["S3 Commander 1.2.3", "Build: release", "Platform: macOS aarch64", "Runtime: Tauri 2.12.4", "Configuration: /data/app", "MIT License"]) expect(text).toContain(part);
  });

  it("opens the configuration folder", async () => {
    await open();
    await press("Open Configuration Folder");
    expect(aboutApi.openConfigDir).toHaveBeenCalled();
  });

  it("copies the details", async () => {
    await open();
    await press("Copy details");
    expect(clipboard.copyText).toHaveBeenCalledWith(expect.stringContaining("S3 Commander 1.2.3"));
  });

  it("closes with the Close button and with Escape", async () => {
    await open();
    await press("Close");
    expect(dialog()).toBeNull();
    await open();
    await act(async () => dialog()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    expect(dialog()).toBeNull();
  });
});
