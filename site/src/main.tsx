import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/gabarito";
import "@fontsource-variable/jetbrains-mono";
import "./styles/app.css";
import { App } from "./App";
import { applyDirection, DirectionProvider, readStoredDirection } from "./lib/direction";
import { installTextures } from "./lib/textures";

// Paint the stored direction before React mounts so the first frame is already in palette.
applyDirection(readStoredDirection());
installTextures();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DirectionProvider>
      <App />
    </DirectionProvider>
  </StrictMode>,
);
