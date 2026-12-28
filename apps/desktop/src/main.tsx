import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import { applyTheme, savedTheme } from "./Theme";
import { framed, TitleBar } from "./TitleBar";

applyTheme(savedTheme());
if (framed()) document.documentElement.classList.add("framed");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {framed() ? (
      <div className="window">
        <TitleBar />
        <div className="window-body">
          <App />
        </div>
      </div>
    ) : (
      <App />
    )}
  </StrictMode>,
);
