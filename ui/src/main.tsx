import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { FlowTimerWidget } from "./components/FlowTimerWidget";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const isTimerWindow = params.get("window") === "timer";

if (isTimerWindow) {
  document.documentElement.classList.remove("dark");
  document.documentElement.classList.add("timer-transparent");
  document.documentElement.style.colorScheme = "light";
  document.documentElement.style.background = "transparent";
  document.body.style.background = "transparent";
} else {
  document.body.classList.add("bg-zinc-950");
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isTimerWindow ? <FlowTimerWidget /> : <App />}
  </React.StrictMode>
);
