import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import Island from "./island";
import "./styles.css";
import { installPointerFx } from "./fx";

const isIsland = getCurrentWindow().label === "island";
if (isIsland) document.documentElement.classList.add("island-root");
else installPointerFx();

// No browser context menu or reload shortcuts in the app window.
window.addEventListener("contextmenu", (e) => {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
});
window.addEventListener("keydown", (e) => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isIsland ? <Island /> : <App />}
  </StrictMode>,
);
