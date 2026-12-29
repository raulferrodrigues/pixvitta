import { app, BrowserWindow, ipcMain } from "electron";
import { autoUpdater } from "electron-updater";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import {
  createUpdateState,
  onCheckFailure,
  onCheckStart,
  onDownloaded,
  onDownloadFailure,
  onDownloadProgress,
  onDownloadStart,
  onInstallFailure,
  onNoUpdate,
  onUpdateAvailable,
  resolveUpdateAction,
  type UpdateState
} from "../../shared/updates";
import { appBuildInfo } from "../app/buildInfo";
import { getUpdateChannel, getUpdatesUnavailableReason, isNativeAppUpdate } from "./updateStatus";

/*
 * App updates come from GitHub Releases through electron-updater. Stable builds
 * follow the "latest" channel and Nightly builds follow "nightly", each reading
 * its own metadata file from its own releases.
 *
 * Nothing downloads on its own. Main checks in the background and keeps the one
 * update state; the Settings modal shows it with a single button that checks,
 * downloads, then restarts to install. A downloaded update also installs when
 * the app quits.
 *
 * The native app replaces this one through the same update, which its update
 * file says. That changes how it installs and restarts: see
 * prepareForNativeApp and installUpdate.
 *
 * Each check fetches the releases feed and one metadata file from GitHub, so
 * background checks stay hours apart.
 *
 * Importing this module registers its IPC, like the other main features.
 */

const STARTUP_CHECK_DELAY_MS = 15_000;
const UPDATE_CHECK_INTERVAL_MS = 4 * 60 * 60 * 1_000;

let state = createUpdateState(
  app.getVersion(),
  getUpdateChannel(appBuildInfo.flavor),
  getUpdatesUnavailableReason({
    isPackaged: app.isPackaged,
    platform: process.platform,
    appImagePath: process.env.APPIMAGE,
    packageTypeMarker: readPackageTypeMarker()
  })
);
let initialized = false;
let activeCheck: Promise<void> | null = null;
let isInstalling = false;

function readPackageTypeMarker(): string | undefined {
  if (!app.isPackaged || process.platform !== "linux") return undefined;

  try {
    return readFileSync(path.join(process.resourcesPath, "package-type"), "utf8");
  } catch {
    return undefined;
  }
}

function errorMessage(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error);
  // electron-updater appends response bodies and stacks; the first line says what failed.
  return message.split("\n", 1)[0] ?? message;
}

function setState(next: UpdateState): void {
  state = next;
  for (const window of BrowserWindow.getAllWindows()) {
    window.webContents.send("updates:state-changed", state);
  }
}

function initializeUpdater(): void {
  if (initialized) return;
  initialized = true;

  autoUpdater.autoDownload = false;
  autoUpdater.autoInstallOnAppQuit = true;
  autoUpdater.allowPrerelease = state.channel === "nightly";
  autoUpdater.channel = state.channel;
  // Setting a channel enables downgrades in electron-updater, so restore the
  // safer policy for both stable and Nightly builds.
  autoUpdater.allowDowngrade = false;

  autoUpdater.on("download-progress", (progress) => {
    setState(onDownloadProgress(state, progress.percent));
  });
  autoUpdater.on("appimage-filename-updated", (updatedPath) => {
    console.info(`${appBuildInfo.name} AppImage updated at ${updatedPath}`);
  });
  autoUpdater.on("error", (error) => {
    console.error(`${appBuildInfo.name} update error`, error);
    // Installers report failures here, after quitAndInstall has returned.
    if (isInstalling) {
      isInstalling = false;
      setState(onInstallFailure(state, errorMessage(error)));
    }
  });
}

// The native app needs libraries this one doesn't. electron-updater's own way,
// dpkg and then apt-get for what is missing, asks for the password twice and
// leaves a broken package if the second is cancelled. apt does both at once, or
// changes nothing. This is electron-updater's setting for it, and it also counts
// for an update that installs when the app quits.
function prepareForNativeApp(): void {
  process.env.ELECTRON_BUILDER_LINUX_PACKAGE_MANAGER = "apt";
}

// Only a check the user asked for shows "checking" and its errors. A background
// check changes the state only when it finds an update, so being offline does
// not leave an error in Settings. A user check that joins a running background
// check still gets its answer, because the state is then "checking".
function runCheck(requestedByUser: boolean): Promise<void> {
  if (state.status === "unavailable" || state.status === "downloading" || state.status === "downloaded") {
    return Promise.resolve();
  }
  initializeUpdater();
  if (requestedByUser) setState(onCheckStart(state));
  if (activeCheck) return activeCheck;

  activeCheck = (async () => {
    try {
      const result = await autoUpdater.checkForUpdates();
      if (result?.isUpdateAvailable) {
        const isNativeApp = isNativeAppUpdate(result.updateInfo);
        if (isNativeApp) prepareForNativeApp();
        setState(onUpdateAvailable(state, result.updateInfo.version, isNativeApp));
      }
      else if (state.status === "checking") setState(onNoUpdate(state));
    } catch (error: unknown) {
      console.error(`${appBuildInfo.name} update check failed`, error);
      if (state.status === "checking") setState(onCheckFailure(state, errorMessage(error)));
    } finally {
      activeCheck = null;
    }
  })();
  return activeCheck;
}

async function checkForUpdates(): Promise<UpdateState> {
  await runCheck(true);
  return state;
}

async function downloadUpdate(): Promise<UpdateState> {
  const version = state.availableVersion;
  if (resolveUpdateAction(state) !== "download" || !version) return state;

  setState(onDownloadStart(state));
  try {
    await autoUpdater.downloadUpdate();
    setState(onDownloaded(state, version));
  } catch (error: unknown) {
    console.error(`${appBuildInfo.name} update download failed`, error);
    setState(onDownloadFailure(state, errorMessage(error)));
  }
  return state;
}

function installUpdate(): void {
  if (resolveUpdateAction(state) !== "install") return;
  isInstalling = true;
  // A relaunch needs this app's own files, and the native app's package has
  // removed them by then.
  autoUpdater.autoRunAppAfterInstall = !state.isNativeApp;
  try {
    // Returns once the installer has finished; a failure has cleared isInstalling.
    autoUpdater.quitAndInstall();
    if (state.isNativeApp && isInstalling) startNativeAppOnQuit();
  } catch (error: unknown) {
    isInstalling = false;
    console.error(`${appBuildInfo.name} update install failed`, error);
    setState(onInstallFailure(state, errorMessage(error)));
  }
}

// Starts after this app has saved everything, as the native app takes over its
// settings and recent sources the first time it runs. Both packages put the
// command on the PATH under the same name.
function startNativeAppOnQuit(): void {
  const command = appBuildInfo.flavor === "nightly" ? "/usr/bin/pixvitta-nightly" : "/usr/bin/pixvitta";
  app.once("quit", () => {
    spawn(command, { detached: true, stdio: "ignore" }).unref();
  });
}

export function startAutomaticUpdates(): void {
  if (state.status === "unavailable") return;

  const startupTimer = setTimeout(() => void runCheck(false), STARTUP_CHECK_DELAY_MS);
  startupTimer.unref();

  const interval = setInterval(() => void runCheck(false), UPDATE_CHECK_INTERVAL_MS);
  interval.unref();
}

ipcMain.handle("updates:get-state", () => state);
ipcMain.handle("updates:check", () => checkForUpdates());
ipcMain.handle("updates:download", () => downloadUpdate());
ipcMain.handle("updates:install", () => installUpdate());
