import React from "react";
import ReactDOM from "react-dom/client";
import App from "./app/App";
import { bootstrapStores } from "./app/bootstrap";
import { ErrorBoundary } from "./shared/ErrorBoundary";
import { Icon } from "./shared/Icon";

const root = ReactDOM.createRoot(
  document.getElementById("root") as HTMLElement,
);

function renderApplication(startProblems: string[]) {
  root.render(
    <React.StrictMode>
      <ErrorBoundary>
        <App startProblems={startProblems} />
      </ErrorBoundary>
    </React.StrictMode>,
  );
}

async function start(): Promise<void> {
  root.render(
    <div aria-live="polite" className="boot-screen" role="status">
      <Icon name="star" size={22} />
      <span>Opening Prompter…</span>
    </div>,
  );

  renderApplication(await bootstrapStores());
}

void start().catch(() => {
  root.render(
    <div className="error-boundary" role="alert">
      <h1>Prompter could not start</h1>
      <p>Quit and reopen the app. If this continues, reinstall Prompter.</p>
    </div>,
  );
});
