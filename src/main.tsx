import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { AboutHost } from "./about/about_dialog";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
    <AboutHost />
  </React.StrictMode>,
);
