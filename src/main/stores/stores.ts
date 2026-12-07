import { app } from "electron";
import path from "node:path";
import type {
  RecentEntry,
  RecentSourceInput,
  SavedMixInput
} from "../../shared/recentSources";
import type { AppSettings, FolderSettings } from "../../shared/settings";
import { FolderSettingsStore } from "./folderSettings";
import { RecentSourcesStore } from "./recentSources";
import { SettingsStore } from "./settings";

/*
 * Stores is the persistence box for main-process features.
 *
 * Callers should ask for persisted app data through plain verbs, such as
 * getSettings, saveSettings, getRecentSources, and saveMix. They should
 * not know which JSON files exist, where userData lives, when data is first
 * loaded, or which store class performs sanitization.
 *
 * The concrete store classes remain in sibling files because they are useful
 * units to test directly, but the rest of main should enter through this file.
 */

let settingsStore: SettingsStore | null = null;
let settingsLoadPromise: Promise<AppSettings> | null = null;

let folderSettingsStore: FolderSettingsStore | null = null;
let folderSettingsLoadPromise: Promise<void> | null = null;

let recentSourcesStore: RecentSourcesStore | null = null;
let recentSourcesLoadPromise: Promise<RecentEntry[]> | null = null;

function getSettingsStore(): SettingsStore {
  // Resolve userData at first use. Tests can redirect app paths after imports,
  // so store construction must not happen while modules are evaluated.
  settingsStore ??= new SettingsStore(path.join(app.getPath("userData"), "settings.json"));
  return settingsStore;
}

async function ensureSettingsLoaded(): Promise<AppSettings> {
  settingsLoadPromise ??= getSettingsStore().load();
  return settingsLoadPromise;
}

function getFolderSettingsStore(): FolderSettingsStore {
  folderSettingsStore ??= new FolderSettingsStore(path.join(app.getPath("userData"), "folder-settings.json"));
  return folderSettingsStore;
}

async function ensureFolderSettingsLoaded(): Promise<void> {
  folderSettingsLoadPromise ??= getFolderSettingsStore().load();
  return folderSettingsLoadPromise;
}

function getRecentSourcesStore(): RecentSourcesStore {
  // Same lazy path rule as settings. Recent sources are userData-backed and
  // should follow Electron's final app path.
  const userData = app.getPath("userData");
  recentSourcesStore ??= new RecentSourcesStore(
    path.join(userData, "recent-sources.json"),
    path.join(userData, "recent-folders.json")
  );
  return recentSourcesStore;
}

async function ensureRecentSourcesLoaded(): Promise<RecentEntry[]> {
  recentSourcesLoadPromise ??= getRecentSourcesStore().load();
  return recentSourcesLoadPromise;
}

export async function getSettings(): Promise<AppSettings> {
  await ensureSettingsLoaded();
  return getSettingsStore().get();
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  await ensureSettingsLoaded();
  return getSettingsStore().save(settings);
}

export async function getFolderSettings(folderPath: string): Promise<FolderSettings> {
  await ensureFolderSettingsLoaded();
  return getFolderSettingsStore().get(folderPath);
}

export async function rememberFolderSettings(folderPath: string, changes: FolderSettings): Promise<FolderSettings> {
  await ensureFolderSettingsLoaded();
  return getFolderSettingsStore().remember(folderPath, changes);
}

export async function getRecentSources(): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().get();
}

export async function saveRecentSource(
  source: RecentSourceInput
): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().add(source);
}

export async function removeRecentSource(
  location: string
): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().remove(location);
}

export async function getSavedMix(id: string): Promise<SavedMixInput | null> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().getMix(id);
}

export async function saveMix(mix: SavedMixInput): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().saveMix(mix);
}

export async function removeSavedMix(id: string): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().removeMix(id);
}

export async function pinSavedMix(id: string, pinned: boolean): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().pinMix(id, pinned);
}

export async function renameSavedMix(id: string, name: string): Promise<RecentEntry[]> {
  await ensureRecentSourcesLoaded();
  return getRecentSourcesStore().renameMix(id, name);
}
