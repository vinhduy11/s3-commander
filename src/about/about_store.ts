import { create } from "zustand";
import { showToast } from "../ops/toast";
import { aboutInfo, type AboutInfo } from "./about_api";

type AboutState = { info: AboutInfo | null; open: () => Promise<void>; close: () => void };

/** The About dialog is open while `info` is set. Opened by the toolbar button and the native app menu. */
export const useAboutStore = create<AboutState>((set) => ({
  info: null,
  open: async () => {
    try {
      set({ info: await aboutInfo() });
    } catch (err) {
      showToast(String(err), false);
    }
  },
  close: () => set({ info: null }),
}));
