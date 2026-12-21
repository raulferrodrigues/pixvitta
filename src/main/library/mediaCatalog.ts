import { createHash } from "node:crypto";
import type {
  MediaCollection,
  MediaItem,
  MediaSource,
  MediaSourceMember
} from "../../shared/media";
import {
  MediaRegistry,
  type RegisteredMediaItem
} from "./mediaRegistry";
import type { MediaResource, ProviderCollection } from "./providers";

function createPublicMediaId(collectionId: string, providerKey: string): string {
  return createHash("sha256")
    .update(collectionId)
    .update("\0")
    .update(providerKey)
    .digest("hex")
    .slice(0, 32);
}

function createMediaUrl(kind: "media" | "thumbnail", id: string): string {
  return `pixvitta-media://${kind}/${id}`;
}

export class MediaCatalog {
  readonly collection: MediaCollection;
  private readonly registry = new MediaRegistry();
  private readonly providerKeys = new Map<string, string>();
  private readonly viewing: ProviderCollection["viewing"];
  private currentKey: string | null = null;

  constructor(
    collectionId: string,
    providerCollection: ProviderCollection,
    members: MediaSourceMember[],
    mixId?: string,
    folder?: MediaSource["folder"]
  ) {
    this.viewing = providerCollection.viewing;
    const registeredItems: RegisteredMediaItem[] = [];
    const items: MediaItem[] = providerCollection.items.map((item) => {
      const id = createPublicMediaId(collectionId, item.key);
      this.providerKeys.set(id, item.key);
      const { externalUrl } = item;
      registeredItems.push({
        id,
        name: item.name,
        kind: item.kind,
        media: item.media,
        thumbnail:
          item.thumbnail.kind === "resource"
            ? item.thumbnail.resource
            : undefined,
        getExternalUrl: typeof externalUrl === "string" ? () => Promise.resolve(externalUrl) : externalUrl,
        localPath: item.localPath
      });

      return {
        id,
        name: item.name,
        kind: item.kind,
        sizeBytes: item.sizeBytes,
        lastOpenedMs: item.lastOpenedMs,
        addedMs: item.addedMs,
        modifiedMs: item.modifiedMs,
        createdMs: item.createdMs,
        ...(item.sourceLabel ? { sourceLabel: item.sourceLabel } : {}),
        url: createMediaUrl("media", id),
        thumbnailUrl:
          item.thumbnail.kind === "direct"
            ? item.thumbnail.url
            : item.thumbnail.kind === "resource"
              ? createMediaUrl("thumbnail", id)
              : null
      };
    });

    this.registry.setItems(registeredItems);
    const selectedItem = providerCollection.selectedKey
      ? providerCollection.items.findIndex(
          (item) => item.key === providerCollection.selectedKey
        )
      : -1;

    this.collection = {
      source: {
        id: collectionId,
        title: providerCollection.title,
        originLabel: providerCollection.origin?.label,
        capabilities: {
          canRefresh: providerCollection.capabilities.canRefresh,
          canSort: providerCollection.capabilities.canSort,
          canDownload: providerCollection.capabilities.canDownload,
          canDownloadCollection:
            providerCollection.capabilities.canDownloadCollection,
          canOpenOrigin: !!providerCollection.origin
        },
        members,
        ...(mixId ? { mixId } : {}),
        ...(folder ? { folder } : {})
      },
      items,
      selectedId:
        selectedItem >= 0
          ? items[selectedItem]?.id ?? null
          : items[0]?.id ?? null
    };
  }

  /** The provider key of the item the renderer last selected. */
  get selectedKey(): string | null {
    return this.currentKey;
  }

  selectMedia(id: string | null): void {
    const key = id === null ? null : this.providerKeys.get(id);
    if (key === undefined) return;
    this.currentKey = key;
    this.viewing?.select(key);
  }

  resolveId(id: string): RegisteredMediaItem | null {
    return this.registry.resolveId(id);
  }

  resolveUrl(url: string): MediaResource | null {
    return this.registry.resolveUrl(url);
  }
}
