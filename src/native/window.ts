import { join } from "node:path";

import {
  BrowserWindow,
  Menu,
  MenuItem,
  app,
  desktopCapturer,
  ipcMain,
  nativeImage,
  screen,
  session,
  systemPreferences,
} from "electron";

import windowIconAsset from "../../assets/desktop/icon.png?asset";

import { resolveApplicationUrl } from "./applicationUrl";
import { config } from "./config";
import { answerOnce, displayStreams } from "./displayMedia";
import { fromApp } from "./ipcGuard";
import { shellLanguage } from "./locale";
import { THUMBNAIL_SIZE, describeSources } from "./screenSources";
import { shellString } from "./startup/startupStrings";
import { updateTrayMenu } from "./tray";
import { installUnreachablePage } from "./unreachable";
import { placeWindow } from "./windowPlace";

// global reference to main window
export let mainWindow: BrowserWindow;

// currently in-use build — fail closed: never default to Stoat/Revolt production
declare const __ZRZUR_APP_URL__: string;
export const BUILD_URL = new URL(
  resolveApplicationUrl({
    packaged: app.isPackaged,
    // another server is for development builds only: an installed app
    // never gives its native bridge to a page someone else chose
    commandLine: app.isPackaged
      ? undefined
      : app.commandLine.getSwitchValue("force-server"),
    environment: app.isPackaged ? undefined : process.env.ZRZUR_DESKTOP_URL,
    bundled: typeof __ZRZUR_APP_URL__ === "string" ? __ZRZUR_APP_URL__ : "",
  }),
);

/** The app page at an app path (from a zrzur:// link), else its start page */
export function appPageUrl(path?: string) {
  return path ? new URL(path, BUILD_URL).toString() : BUILD_URL.toString();
}

// internal window state
let shouldQuit = false;
// the window has been put on screen (or was asked to start hidden)
let revealed = false;
// the page has painted, failed to load, or took too long: nothing to wait for
let pageReady = false;
let whenPageReady: (() => void) | undefined;

/** Milliseconds since the app process started, for the start-up timing line */
export const sinceStart = () => Math.round(process.uptime() * 1000);

function markPageReady() {
  if (pageReady) return;
  console.info(`[startup] first paint at ${sinceStart()} ms`);
  pageReady = true;
  whenPageReady?.();
  whenPageReady = undefined;
}

/** False while the start-up window is still in front of a hidden main window */
export function mainWindowRevealed() {
  return revealed;
}

// load the window icon
const windowIcon = nativeImage.createFromDataURL(windowIconAsset);

// windowIcon.setTemplateImage(true);

/**
 * Create the main application window
 */
/** Started with --hidden or "start minimised to tray": no window at start */
export function startsHidden() {
  return app.commandLine.hasSwitch("hidden") || config.startMinimisedToTray;
}

/**
 * Create the main application window. It is never shown empty: it stays
 * hidden until `revealMainWindow`, which waits for the page's first paint.
 * With `load: false` the page is loaded later by `loadMainWindow` (the
 * start-up window first finds out whether an update replaces this version).
 */
export function createMainWindow(
  startPath?: string,
  options: { load?: boolean } = {},
) {
  const startHidden = startsHidden();
  revealed = startHidden;
  pageReady = false;
  const isMacOS = process.platform === "darwin";

  // create the window
  // where and how big: the size and place it had, when that still fits on
  // a screen; else 1280×720 in the middle of the main screen (smaller on a
  // small one). Never smaller than 940×500, the narrowest the app's three
  // columns fit in, unless the screen itself is smaller.
  const place = placeWindow(
    config.windowState,
    screen.getAllDisplays().map((d) => d.workArea),
    screen.getPrimaryDisplay().workArea,
  );
  mainWindow = new BrowserWindow({
    minWidth: place.minWidth,
    minHeight: place.minHeight,
    width: place.width,
    height: place.height,
    x: place.x,
    y: place.y,
    // the app's own ground (--surface-frame), so no other colour flashes
    backgroundColor: "#0D0E16",
    frame: isMacOS ? true : !config.customFrame,
    titleBarStyle: isMacOS ? "hidden" : "default",
    trafficLightPosition: isMacOS ? { x: 8, y: 8 } : undefined,
    icon: windowIcon,
    show: false,
    webPreferences: {
      // relative to `.vite/build`
      preload: join(__dirname, "preload.js"),
      contextIsolation: true,
      nodeIntegration: false,
      // explicit, so a future default change can't weaken them
      sandbox: true,
      webSecurity: true,
      allowRunningInsecureContent: false,
      spellcheck: true,
      // hidden in the tray or minimised, the page keeps its full pace: the
      // browser slowed its timers to about one a minute, the connection's
      // heartbeat ran late, and messages and their notifications came late
      // or after a reconnect (owner, 2026-11-29)
      backgroundThrottling: false,
    },
  });

  // hide the options
  mainWindow.setMenu(null);

  // first paint is ready
  mainWindow.once("ready-to-show", markPageReady);
  // The address does not load (no network, site down, gateway error): the
  // window shows Zrzur's own page, keeps trying and opens the app by itself.
  // Never a browser error, never an empty window.
  installUnreachablePage(mainWindow, BUILD_URL, {
    controls: !isMacOS && config.customFrame,
    ready: markPageReady,
  });

  // load the entrypoint
  if (options.load !== false) loadMainWindow(startPath);

  // minimise window to tray
  mainWindow.on("close", (event) => {
    if (!shouldQuit && config.minimiseToTray) {
      event.preventDefault();
      mainWindow.hide();
    }
  });

  // update tray menu when window is shown/hidden
  mainWindow.on("show", updateTrayMenu);
  mainWindow.on("hide", updateTrayMenu);

  // keep track of window state
  function generateState() {
    config.windowState = {
      x: mainWindow.getPosition()[0],
      y: mainWindow.getPosition()[1],
      width: mainWindow.getSize()[0],
      height: mainWindow.getSize()[1],
      isMaximised: mainWindow.isMaximized(),
    };
  }

  mainWindow.on("maximize", generateState);
  mainWindow.on("unmaximize", generateState);
  mainWindow.on("moved", generateState);
  mainWindow.on("resized", generateState);

  // rebind zoom controls to be more sensible
  mainWindow.webContents.on("before-input-event", (event, input) => {
    if (
      (input.control || input.meta) &&
      (input.key === "=" || input.key === "+")
    ) {
      // zoom in (+)
      event.preventDefault();
      mainWindow.webContents.setZoomLevel(
        mainWindow.webContents.getZoomLevel() + 1,
      );
    } else if ((input.control || input.meta) && input.key === "-") {
      // zoom out (-)
      event.preventDefault();
      mainWindow.webContents.setZoomLevel(
        mainWindow.webContents.getZoomLevel() - 1,
      );
    } else if ((input.control || input.meta) && input.key === "0") {
      // reset zoom to default.
      event.preventDefault();
      mainWindow.webContents.setZoomLevel(0);
    } else if (
      input.key === "F5" ||
      ((input.control || input.meta) && input.key.toLowerCase() === "r")
    ) {
      event.preventDefault();
      mainWindow.webContents.reload();
    }
  });

  // send the config (the preload also reads it once, synchronously, before
  // the page's first script: see world/config.ts)
  mainWindow.webContents.on("did-finish-load", () => config.sync());

  // Only show native spelling suggestions for an actual misspelling in an
  // editable field. Other clicks belong to the web client's own context menus.
  mainWindow.webContents.on("context-menu", (_, params) => {
    if (!params.isEditable || !config.spellchecker || !params.misspelledWord) {
      return;
    }
    const menu = new Menu();

    // add all suggestions
    for (const suggestion of params.dictionarySuggestions) {
      menu.append(
        new MenuItem({
          label: suggestion,
          click: () => mainWindow.webContents.replaceMisspelling(suggestion),
        }),
      );
    }

    // allow users to add the misspelled word to the dictionary
    if (params.misspelledWord) {
      menu.append(
        new MenuItem({
          label: shellString(shellLanguage(), "addToDictionary"),
          click: () =>
            mainWindow.webContents.session.addWordToSpellCheckerDictionary(
              params.misspelledWord,
            ),
        }),
      );
    }

    // show menu if we've generated enough entries
    if (menu.items.length > 0) {
      menu.popup();
    }
  });

  // Create display media request handler
  let pendingPick: ((idx: number, audio: boolean) => void) | undefined;
  ipcMain.on("screenPickerCallback", (event, idx: unknown, audio: unknown) => {
    // only the app window may answer the picker
    if (event.sender !== mainWindow.webContents) return;
    const pick = pendingPick;
    pendingPick = undefined;
    pick?.(typeof idx === "number" ? idx : -1, audio === true);
  });

  session.defaultSession.setDisplayMediaRequestHandler(
    (request, electronCallback) => {
      // answered once; a refusal is null (an empty object throws in the
      // main process: see displayMedia.ts)
      const callback = answerOnce(electronCallback, (error) =>
        console.error("[screen share] answer failed", error),
      );
      // Screen capture is only for the app itself, never for another origin
      // that ends up in a frame (embeds, links that slipped through)
      let origin: string | undefined;
      try {
        origin = request.frame ? new URL(request.frame.url).origin : undefined;
      } catch {
        origin = undefined;
      }
      if (origin !== BUILD_URL.origin) {
        callback(null);
        return;
      }

      // a new request replaces one whose picker was never answered
      pendingPick?.(-1, false);
      pendingPick = undefined;

      desktopCapturer
        .getSources({
          types: ["screen", "window"],
          fetchWindowIcons: true,
          // a small picture of each screen and window for the picker
          thumbnailSize: THUMBNAIL_SIZE,
        })
        .then((sources) => {
          // Shortcut for linux wayland.
          if (sources.length == 1) {
            callback(displayStreams(sources, 0, true, request.audioRequested));
            return;
          }
          pendingPick = (idx, audio) =>
            callback(
              displayStreams(sources, idx, audio, request.audioRequested),
            );
          // previews and icons; a window whose icon or picture the
          // system could not read is still listed, with a plain symbol
          mainWindow.webContents.send("screenPicker", describeSources(sources));
        })
        .catch(() => {
          pendingPick = undefined;
          callback(null);
        });
    },
    { useSystemPicker: useSystemPicker() },
  );

  // push world events to the window
  // only the app's own page may move its window
  ipcMain.on("minimise", (event) => fromApp(event) && mainWindow.minimize());
  ipcMain.on("maximise", (event) => {
    if (!fromApp(event)) return;
    if (mainWindow.isMaximized()) mainWindow.unmaximize();
    else mainWindow.maximize();
  });
  ipcMain.on("close", (event) => fromApp(event) && mainWindow.close());
  // a notification was clicked: the window comes back from the tray or the
  // taskbar and in front (the page alone could not do it)
  ipcMain.on("focusWindow", (event) => {
    if (!fromApp(event) || mainWindow.isDestroyed()) return;
    if (mainWindow.isMinimized()) mainWindow.restore();
    mainWindow.show();
    mainWindow.focus();
  });
  // a call rings: the taskbar button flashes until the window is used (or
  // the ringing stops); a focused window does not flash
  ipcMain.on("callAttention", (event, on: unknown) => {
    if (event.sender !== mainWindow.webContents) return;
    mainWindow.flashFrame(on === true && !mainWindow.isFocused());
  });
  // settings that need a restart offer one (Desktop settings page)
  ipcMain.on("relaunch", (event) => {
    if (event.sender !== mainWindow.webContents) return;
    app.relaunch();
    quitApp();
  });

  // mainWindow.webContents.openDevTools();

  // let i = 0;
  // setInterval(() => setBadgeCount((++i % 30) + 1), 1000);
}

/**
 * Which picker asks what to share. Zrzur's own (screens and windows with
 * previews, quality, what is shown) whenever the system lets the app list
 * them. On macOS that needs "Screen & System Audio Recording": without it
 * the list cannot be read, and the system's own picker (macOS 15+) asks
 * instead, which needs no permission. Read once per start: macOS applies a
 * new permission only after the app is reopened.
 *
 * The system picker is the fallback, not the default: the page's capture
 * starts its 10-second start-up clock before the person has chosen there,
 * and a slower choice ended in "Timeout starting video source".
 */
function useSystemPicker() {
  if (process.platform !== "darwin") return false;
  try {
    return systemPreferences.getMediaAccessStatus("screen") !== "granted";
  } catch {
    return true;
  }
}

/** Loads the app page into the main window (once) */
export function loadMainWindow(startPath?: string) {
  console.info(`[startup] page asked for at ${sinceStart()} ms`);
  mainWindow.webContents.once("did-finish-load", () =>
    console.info(`[startup] page loaded at ${sinceStart()} ms`),
  );
  // never wait longer than this for a first paint
  setTimeout(markPageReady, 10_000);
  mainWindow.loadURL(appPageUrl(startPath)).catch(() => markPageReady());
}

/**
 * Puts the main window on screen as soon as its page has painted, then calls
 * `shown`. A start that asked for a hidden window stays hidden.
 */
export function revealMainWindow(shown?: () => void) {
  const reveal = () => {
    if (mainWindow.isDestroyed()) return;
    if (!revealed) {
      revealed = true;
      // maximise the window if it was maximised before (this also shows it)
      if (config.windowState.isMaximised) mainWindow.maximize();
      mainWindow.show();
      mainWindow.focus();
    }
    shown?.();
  };
  if (pageReady) reveal();
  else whenPageReady = reveal;
}

/**
 * Quit the entire app
 */
export function quitApp() {
  shouldQuit = true;
  mainWindow.close();
}

// Ensure global app quit works properly
app.on("before-quit", () => {
  shouldQuit = true;
});
