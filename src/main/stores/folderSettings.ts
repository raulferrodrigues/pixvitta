import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import path from "node:path";
import type { FolderSettings } from "../../shared/settings";
import { isMediaScaleMode, isViewerLayout, normalizeFileOrder } from "./settings";

/*
 * What each local folder remembers, as JSON keyed by the folder's path. A
 * folder gets an entry the first time one of its settings changes while it is
 * open on its own; the oldest entries go once the store is full.
 */

const maxRememberedFolders = 1000;

// Treat stored or received folder settings as untrusted input: keep only the
// known keys with valid values.
function sanitizeFolderSettings(value: unknown): FolderSettings {
  const raw = value && typeof value === "object" ? (value as Record<string, unknown>) : {};
  const fileOrder = normalizeFileOrder(raw.fileOrder);
  return {
    ...(fileOrder ? { fileOrder } : {}),
    ...(typeof raw.reverseFileOrder === "boolean" ? { reverseFileOrder: raw.reverseFileOrder } : {}),
    ...(isViewerLayout(raw.viewerLayout) ? { viewerLayout: raw.viewerLayout } : {}),
    ...(isMediaScaleMode(raw.mediaScaleMode) ? { mediaScaleMode: raw.mediaScaleMode } : {}),
    ...(raw.viewMode === "single" || raw.viewMode === "continuous" ? { viewMode: raw.viewMode } : {})
  };
}

export class FolderSettingsStore {
  // In the order folders last changed, oldest first.
  private folders = new Map<string, FolderSettings>();
  // Writes run one after another, so an older one never lands last.
  private writing: Promise<void> = Promise.resolve();

  constructor(private readonly storePath: string) {}

  // A missing or unreadable file means no folder remembers anything yet.
  async load(): Promise<void> {
    try {
      const stored: unknown = JSON.parse(await readFile(this.storePath, "utf8"));
      const entries = stored && typeof stored === "object" ? Object.entries(stored) : [];
      this.folders = new Map(
        entries.slice(-maxRememberedFolders).map(([folderPath, settings]) => [folderPath, sanitizeFolderSettings(settings)])
      );
    } catch {
      this.folders = new Map();
    }
  }

  get(folderPath: string): FolderSettings {
    return this.folders.get(folderPath) ?? {};
  }

  // Merges changes into what the folder remembers and returns the result. A
  // failed write leaves the folder as it was.
  async remember(folderPath: string, changes: unknown): Promise<FolderSettings> {
    const previous = this.folders.get(folderPath);
    const settings = { ...previous, ...sanitizeFolderSettings(changes) };
    this.folders.delete(folderPath);
    this.folders.set(folderPath, settings);
    for (const oldest of this.folders.keys()) {
      if (this.folders.size <= maxRememberedFolders) break;
      this.folders.delete(oldest);
    }
    const contents = `${JSON.stringify(Object.fromEntries(this.folders), null, 2)}\n`;
    const write = this.writing.catch(() => {}).then(() => this.write(contents));
    this.writing = write;
    try {
      await write;
    } catch (error) {
      if (this.folders.get(folderPath) === settings) {
        if (previous) this.folders.set(folderPath, previous);
        else this.folders.delete(folderPath);
      }
      throw error;
    }
    return settings;
  }

  // Through a temporary file, so a crash mid-write leaves the old file whole.
  private async write(contents: string): Promise<void> {
    const temporaryPath = `${this.storePath}.tmp`;
    await mkdir(path.dirname(this.storePath), { recursive: true });
    await writeFile(temporaryPath, contents);
    await rename(temporaryPath, this.storePath);
  }
}
