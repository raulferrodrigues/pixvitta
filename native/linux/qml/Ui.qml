pragma Singleton
import QtQuick
import Pixvitta

// What the window looks like right now, shared by the controls and Main. None
// of it is remembered.
QtObject {
    // How many times its normal size the interface is. Main scales the window's
    // content by it, and popups, which are not part of that, scale themselves.
    readonly property real scale: Math.pow(1.2, Viewer.settings.interfaceZoom / 2)
    property bool filmstripVisible: true
    property real filmstripWidth: 168
    // The panel of what the collection is made of, and the room it takes.
    property bool sourcesVisible: false
    property real sourcesWidth: 0
    // The panel of the downloads, which closes with the last one, and the room
    // it takes.
    property bool downloadsVisible: false
    property real downloadsWidth: 0
    readonly property int downloadCount: Viewer.downloads.count
    onDownloadCountChanged: downloadsVisible = downloadsVisible && downloadCount > 0
    property bool fullscreen: false
    // Whether videos loop, until the setting for it changes.
    property bool looping: Viewer.settings.videoLoop
    // The player, for the buttons outside the media. Set by MediaArea.
    property VideoItem player: null
    readonly property PointerWatcher pointer: PointerWatcher {}
    readonly property DesktopSettings desktop: DesktopSettings {}
    // A menu is open, so what it hangs from has to stay.
    property bool menuOpen: false

    // The mix whose name is being edited, by its ID.
    property string renamingMix
    // What was typed so far, as the field goes when the list changes.
    property var mixDraft: null
    onRenamingMixChanged: mixDraft = null
    // The mix whose name was, until what shows it has the keyboard focus back.
    property string renamedMix

    readonly property bool loopSetting: Viewer.settings.videoLoop
    onLoopSettingChanged: looping = loopSetting

    signal folderWanted
    // Another folder for the open collection.
    signal anotherFolderWanted
    // The dialog to open an address with.
    signal webWanted
    // The dialog to sign in to ExHentai with.
    signal signInWanted
    // `page` is "settings" or "shortcuts".
    signal settingsWanted(string page)
    // The context menu for a file, at the pointer or on `item`.
    signal menuWanted(string mediaId, bool isVideo, Item item)

    // The context menu for a mix in Viewer.recents, at the pointer or below
    // `item`.
    signal mixMenuWanted(var mix, Item item)

    // What the keys do on `item`, which shows a mix. False for the others.
    function pressMixKey(event, mix, item) {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier))
            mixMenuWanted(mix, item)
        else if (event.key === Qt.Key_F2 && mix.pinned)
            renamingMix = mix.mix
        else
            return false
        return true
    }

    // Hiding the panel with the field in it is leaving the field.
    onSourcesVisibleChanged: {
        if (!sourcesVisible && renamingMix !== "" && mixDraft !== null)
            Viewer.renameMix(renamingMix, mixDraft)
        renamingMix = ""
    }

    // Gives `item`, which shows a mix, the focus after its name was edited.
    function focusRenamed(mix, item) {
        if (mix && renamedMix !== "" && renamedMix === mix.mix) {
            renamedMix = ""
            item.forceActiveFocus(Qt.TabFocusReason)
        }
    }

    // How long an animation takes: no time if the user wants less movement.
    function duration(milliseconds) {
        return desktop.lessMotion ? 0 : milliseconds
    }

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
