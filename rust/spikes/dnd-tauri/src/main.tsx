import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";

// No <StrictMode>: it mounts twice in development and would register the drop listeners twice.
createRoot(document.getElementById("root")!).render(<App />);
