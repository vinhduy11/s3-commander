import { describe, expect, it } from "vitest";
import { baseName, dirName, isLocalRoot, joinLocal, parentLocal } from "./local_path";

describe("local paths on macOS, Linux and Windows", () => {
  it("knows the roots", () => {
    for (const root of ["", "/", "C:\\", "c:", "D:/"]) expect(isLocalRoot(root)).toBe(true);
    for (const inner of ["/home", "C:\\Users", "D:/x"]) expect(isLocalRoot(inner)).toBe(false);
  });

  it("joins with the separator of the folder", () => {
    expect(joinLocal("/", "etc")).toBe("/etc");
    expect(joinLocal("/home", "me")).toBe("/home/me");
    expect(joinLocal("C:\\", "Users")).toBe("C:\\Users");
    expect(joinLocal("C:\\Users", "me")).toBe("C:\\Users\\me");
  });

  it("goes to the parent and names the folder left, null at a root", () => {
    expect(parentLocal("/home")).toEqual({ path: "/", focusName: "home" });
    expect(parentLocal("/a/b")).toEqual({ path: "/a", focusName: "b" });
    expect(parentLocal("/")).toBeNull();
    expect(parentLocal("C:\\Users")).toEqual({ path: "C:\\", focusName: "Users" });
    expect(parentLocal("C:\\Users\\me")).toEqual({ path: "C:\\Users", focusName: "me" });
    expect(parentLocal("C:\\")).toBeNull();
  });

  it("splits a file path into folder and name", () => {
    expect(dirName("/a/b.txt")).toBe("/a");
    expect(dirName("/b.txt")).toBe("/");
    expect(dirName("C:\\a\\b.txt")).toBe("C:\\a");
    expect(dirName("C:\\b.txt")).toBe("C:\\");
    expect(baseName("/a/b.txt")).toBe("b.txt");
    expect(baseName("C:\\a\\b.txt")).toBe("b.txt");
  });
});
