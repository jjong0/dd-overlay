import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import Hud from "./Hud";
import "./styles.css";

// The same page serves the main window and the in-game HUD window.
const isHud = (window as unknown as { __DD_HUD__?: boolean }).__DD_HUD__ === true;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isHud ? <Hud /> : <App />}</React.StrictMode>,
);
