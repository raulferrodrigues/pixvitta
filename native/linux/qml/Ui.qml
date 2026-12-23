pragma Singleton
import QtQuick
import Pixvitta

// What the window looks like right now, shared by the controls and Main. None
// of it is remembered.
QtObject {
    property bool filmstripVisible: true
    property real filmstripWidth: 168
    property bool fullscreen: false
    // Whether videos loop, until the setting for it changes.
    property bool looping: Viewer.settings.videoLoop
    // The player, for the buttons outside the media. Set by MediaArea.
    property VideoItem player: null
    readonly property PointerWatcher pointer: PointerWatcher {}
    // A menu is open, so what it hangs from has to stay.
    property bool menuOpen: false

    readonly property bool loopSetting: Viewer.settings.videoLoop
    onLoopSettingChanged: looping = loopSetting

    signal folderWanted
    // The dialog to open an address with.
    signal webWanted
    // The dialog to sign in to ExHentai with.
    signal signInWanted
    // `page` is "settings" or "shortcuts".
    signal settingsWanted(string page)
    // The context menu for a file, at the pointer or on `item`.
    signal menuWanted(string mediaId, bool isVideo, Item item)

    // Whether the pointer is over an item, or within `margin` of it.
    function pointerNear(item, margin) {
        if (!pointer.inside)
            return false
        const at = item.mapFromItem(null, pointer.position.x, pointer.position.y)
        return at.x >= -margin && at.x <= item.width + margin && at.y >= -margin && at.y <= item.height + margin
    }

    function togglePlayback() {
        if (Viewer.currentIsVideo && player)
            player.paused = !player.paused
    }

    function toggleViewMode() {
        const settings = Viewer.settings
        settings.viewMode = settings.viewMode === Settings.Continuous ? Settings.Single : Settings.Continuous
    }
}
