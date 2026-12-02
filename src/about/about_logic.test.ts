import { describe, expect, it } from "vitest";
import { aboutText, buildLine, fileManagerName } from "./about_logic";

const info = { version: "1.2.3", tauri_version: "2.12.4", platform: "macOS aarch64", config_dir: "/data/app", build: "release" };

describe("about text", () => {
  it("lists every fact the dialog shows, one per line, for the clipboard", () => {
    expect(aboutText(info)).toBe(["S3 Commander 1.2.3", "Build: release", "Platform: macOS aarch64", "Runtime: Tauri 2.12.4", "Configuration: /data/app"].join("\n"));
  });

  it("names the build line", () => {
    expect(buildLine("dev")).toBe("Build: dev");
  });

  it("names the file manager of the platform", () => {
    expect(fileManagerName("macOS aarch64")).toBe("Finder");
    expect(fileManagerName("Windows x86_64")).toBe("Explorer");
    expect(fileManagerName("Linux x86_64")).toBe("file manager");
  });
});
