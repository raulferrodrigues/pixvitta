export type FileOrder = "name" | "kind" | "last-opened" | "date-added" | "modified" | "created" | "size" | "random";

export type MediaScaleMode = "native-or-smaller" | "fit-window";

export type ViewerLayout = "classic" | "immersive";

export type AppSettings = {
  videoAutoplay: boolean;
  videoLoopByDefault: boolean;
  videoVolume: number;
  videoMuted: boolean;
  fileOrder: FileOrder;
  reverseFileOrder: boolean;
  wrapNavigation: boolean;
  includeHidden: boolean;
  showVideoControls: boolean;
  unobtrusiveViewerControls: boolean;
  mediaScaleMode: MediaScaleMode;
  viewerLayout: ViewerLayout;
  glowEffects: boolean;
};

export const defaultSettings: AppSettings = {
  videoAutoplay: false,
  videoLoopByDefault: true,
  videoVolume: 1,
  videoMuted: false,
  fileOrder: "name",
  reverseFileOrder: false,
  wrapNavigation: true,
  includeHidden: false,
  showVideoControls: true,
  unobtrusiveViewerControls: false,
  mediaScaleMode: "native-or-smaller",
  viewerLayout: "classic",
  glowEffects: false
};

export type ViewMode = "single" | "continuous";

// What a local folder remembers when it is open on its own. Each key it has
// overrides the app setting while the folder is open; a key it lacks follows
// the app setting. View mode is not an app setting, so a folder without one
// keeps whichever view is showing.
export type FolderSettings = Partial<
  Pick<AppSettings, "fileOrder" | "reverseFileOrder" | "viewerLayout" | "mediaScaleMode">
> & { viewMode?: ViewMode };

// The settings in effect while a folder is open: the app settings with what the
// folder remembers on top.
export function withFolderSettings(settings: AppSettings, folder: FolderSettings | null | undefined): AppSettings {
  if (!folder) return settings;
  return {
    ...settings,
    fileOrder: folder.fileOrder ?? settings.fileOrder,
    reverseFileOrder: folder.reverseFileOrder ?? settings.reverseFileOrder,
    viewerLayout: folder.viewerLayout ?? settings.viewerLayout,
    mediaScaleMode: folder.mediaScaleMode ?? settings.mediaScaleMode
  };
}

// The part of a settings change a folder remembers.
export function folderSettingsIn(changes: Partial<AppSettings>): FolderSettings {
  return {
    ...(changes.fileOrder !== undefined ? { fileOrder: changes.fileOrder } : {}),
    ...(changes.reverseFileOrder !== undefined ? { reverseFileOrder: changes.reverseFileOrder } : {}),
    ...(changes.viewerLayout !== undefined ? { viewerLayout: changes.viewerLayout } : {}),
    ...(changes.mediaScaleMode !== undefined ? { mediaScaleMode: changes.mediaScaleMode } : {})
  };
}
