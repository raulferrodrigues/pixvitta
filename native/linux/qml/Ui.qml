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
    // Where the pointer is in the window, and whether it is there at all.
    property point pointer
    property bool pointerInside: false
    // A menu is open, so what it hangs from has to stay.
    property bool menuOpen: false

    readonly property bool loopSetting: Viewer.settings.videoLoop
    onLoopSettingChanged: looping = loopSetting

    signal folderWanted
    // `page` is "settings" or "shortcuts".
    signal settingsWanted(string page)
    // The context menu for a file, at the pointer or on `item`.
    signal menuWanted(string mediaId, bool isVideo, Item item)

    function togglePlayback() {
        if (Viewer.currentIsVideo && player)
            player.paused = !player.paused
    }

    function toggleViewMode() {
        const settings = Viewer.settings
        settings.viewMode = settings.viewMode === Settings.Continuous ? Settings.Single : Settings.Continuous
    }
}
