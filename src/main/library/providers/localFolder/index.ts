import { randomBytes } from "node:crypto";
import { stat } from "node:fs/promises";
import path from "node:path";
import { createMediaFileResponse } from "../../../media/mediaResponses";
import { scanFolder } from "../../../media/mediaScanner";
import { withFolderSettings } from "../../../../shared/settings";
import { isSupportedMediaPath } from "../../../utils/mediaTypes";
import {
  ProviderError,
  type MediaProvider,
  type ProviderCollection,
  type ProviderLoadRequest
} from "../provider";

export class LocalFolderProvider implements MediaProvider {
  readonly id = "local-folder";
  readonly sourceKind = "folder";
  // One seed per folder, so refreshing several merged folders keeps each order.
  private readonly randomSeeds = new Map<string, string>();

  matches(location: string): boolean {
    return path.isAbsolute(location);
  }

  async load(request: ProviderLoadRequest): Promise<ProviderCollection> {
    const requestedPath = path.resolve(request.location);
    let details;
    try {
      details = await stat(requestedPath);
    } catch {
      throw new ProviderError("not-found", "The local path could not be found.");
    }

    const selectedFile = details.isFile()
      ? requestedPath
      : undefined;
    if (selectedFile && !isSupportedMediaPath(selectedFile)) {
      throw new ProviderError("unsupported-location", "The selected file type is not supported.");
    }

    const folderPath = details.isDirectory()
      ? requestedPath
      : details.isFile()
        ? path.dirname(requestedPath)
        : null;
    if (!folderPath) {
      throw new ProviderError("unsupported-location", "The local path is not a directory or media file.");
    }

    const folderSettings = await request.folderSettings?.(folderPath);
    const settings = withFolderSettings(request.settings, folderSettings);
    const randomSeed = this.randomSeedFor(
      folderPath,
      settings.fileOrder,
      request.refresh
    );
    const result = await scanFolder(folderPath, {
      fileOrder: settings.fileOrder,
      reverse: settings.reverseFileOrder,
      includeHidden:
        request.settings.includeHidden ||
        (!!selectedFile && path.basename(selectedFile).startsWith(".")),
      randomSeed
    });
    const selectedItem = selectedFile
      ? result.items.find((item) => item.absolutePath === selectedFile)
      : undefined;

    if (selectedFile && !selectedItem) {
      throw new ProviderError("unsupported-location", "The selected file is not supported.");
    }

    return {
      canonicalLocation: result.folderPath,
      title: path.basename(result.folderPath) || result.folderPath,
      capabilities: {
        canRefresh: true,
        canSort: true,
        canDownload: false,
        canDownloadCollection: false
      },
      remember: true,
      ...(folderSettings ? { folderSettings } : {}),
      items: result.items.map((item) => ({
        key: item.id,
        name: item.name,
        kind: item.kind,
        sizeBytes: item.sizeBytes,
        lastOpenedMs: item.lastOpenedMs,
        addedMs: item.addedMs,
        modifiedMs: item.modifiedMs,
        createdMs: item.createdMs,
        media: {
          respond: (mediaRequest) =>
            createMediaFileResponse(item.absolutePath, mediaRequest.headers)
        },
        thumbnail: {
          kind: "direct",
          url: item.thumbnailUrl
        },
        localPath: item.absolutePath
      })),
      selectedKey: selectedItem?.id ?? result.items[0]?.id ?? null
    };
  }

  private randomSeedFor(
    folderPath: string,
    fileOrder: ProviderLoadRequest["settings"]["fileOrder"],
    refresh: boolean
  ): string | undefined {
    if (fileOrder !== "random") {
      this.randomSeeds.clear();
      return undefined;
    }

    const existingSeed = this.randomSeeds.get(folderPath);
    if (refresh && existingSeed) return existingSeed;

    const seed = randomBytes(16).toString("hex");
    this.randomSeeds.set(folderPath, seed);
    return seed;
  }
}
