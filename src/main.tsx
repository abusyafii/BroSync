import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { loadPreferences } from "./lib/storage";
import "./index.css";

document.documentElement.dataset.theme = loadPreferences().theme;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
