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
