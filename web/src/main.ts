import "./style.css";
import { fetchSnapshot, quitApp, SessionExpired } from "./api.ts";
import { mascotSvg } from "./mascot.ts";
import { renderOverview } from "./overview.ts";
import { mountSettings } from "./settings.ts";

const POLL_MS = 1000;

const banner = document.getElementById("banner") as HTMLDivElement;
const overview = document.getElementById("overview") as HTMLElement;
const settings = document.getElementById("settings") as HTMLElement;

(document.getElementById("brand-mark") as HTMLElement).innerHTML = mascotSvg("coding", {
  size: 28,
});

function showBanner(text: string | null): void {
  banner.hidden = text == null;
  banner.textContent = text ?? "";
}

function expired(): void {
  showBanner("This dashboard session has ended. Run `disclaude dashboard` to open a new one.");
}

let settingsMounted = false;
let closed = false;

function showClosed(): void {
  closed = true;
  (document.querySelector("main") as HTMLElement).replaceChildren(
    Object.assign(document.createElement("p"), {
      className: "closed",
      textContent: "disclaude is closed. Start it again from your app menu.",
    }),
  );
  (document.getElementById("quit") as HTMLButtonElement).hidden = true;
}

(document.getElementById("quit") as HTMLButtonElement).addEventListener("click", async (event) => {
  const button = event.currentTarget as HTMLButtonElement;
  if (
    !window.confirm("Quit disclaude? Discord stops showing your activity until you open it again.")
  )
    return;
  button.disabled = true;
  try {
    await quitApp();
    showClosed();
  } catch (error) {
    button.disabled = false;
    if (error instanceof SessionExpired) expired();
    else showBanner("disclaude could not be closed.");
  }
});

function route(): void {
  const tab = location.hash === "#settings" ? "settings" : "overview";
  overview.hidden = tab !== "overview";
  settings.hidden = tab !== "settings";
  for (const link of document.querySelectorAll<HTMLAnchorElement>("nav a")) {
    link.classList.toggle("active", link.dataset.tab === tab);
  }
  if (tab === "settings" && !settingsMounted) {
    settingsMounted = true;
    mountSettings(settings, expired);
  }
}

async function poll(): Promise<void> {
  if (closed) return;
  try {
    const snapshot = await fetchSnapshot();
    showBanner(null);
    (document.getElementById("version") as HTMLElement).textContent = `v${snapshot.version}`;
    renderOverview(overview, snapshot);
    setTimeout(poll, POLL_MS);
  } catch (error) {
    if (error instanceof SessionExpired) {
      expired();
      return;
    }
    showBanner("The disclaude daemon does not answer. Is it still running?");
    setTimeout(poll, POLL_MS * 3);
  }
}

window.addEventListener("hashchange", route);
route();
void poll();
