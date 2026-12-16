import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { HighlightPopup } from "./components/HighlightPopup";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const isHighlightPopup = params.get("popup") === "highlight";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isHighlightPopup ? <HighlightPopup /> : <App />}
  </React.StrictMode>
);
