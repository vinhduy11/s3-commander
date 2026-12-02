import { InfoIcon } from "../icons";
import { useAboutStore } from "./about_store";

/** Toolbar button; the dialog itself is `AboutHost`, mounted at the root. */
export const AboutButton = () => (
  <button type="button" aria-haspopup="dialog" onClick={() => void useAboutStore.getState().open()}><InfoIcon />About</button>
);
