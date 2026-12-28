// SPDX-License-Identifier: GPL-3.0-or-later
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { windowFrame } from "./ipc/window";
import "@fontsource-variable/manrope/wght.css";
import "@fontsource-variable/montserrat/wght.css";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("Root element is missing");
}

document.documentElement.dataset.frame = windowFrame();

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
