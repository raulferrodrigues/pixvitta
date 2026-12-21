import QtQuick
import Pixvitta

// The buttons both layouts are made of, used as ControlButtons.OpenFolder and
// so on. A layout only places and sizes them.
QtObject {
    component OpenFolder: IconButton {
        glyph: Icons.folderOpen
        text: qsTr("Open folder")
        onClicked: Ui.folderWanted()
    }

    component RecentFolders: IconButton {
        id: recentButton

        glyph: Icons.recent
        text: qsTr("Recent folders")
        popupOpen: recentMenu.visible
        onClicked: recentMenu.visible ? recentMenu.close() : recentMenu.open()

        Menu {
            id: recentMenu
            y: recentButton.height + 6

            MenuLabel { text: qsTr("Recent folders") }
            Instantiator {
                model: Viewer.recentFolders
                delegate: MenuItem {
                    required property var modelData
                    required property int index

                    text: modelData.name
                    checked: index === 0
                    onTriggered: Viewer.openRecent(index)
                }
                onObjectAdded: (index, object) => recentMenu.insertItem(index + 1, object)
                onObjectRemoved: (index, object) => recentMenu.removeItem(object)
            }
        }
    }

    component Refresh: IconButton {
        glyph: Icons.refresh
        text: qsTr("Refresh folder")
        onClicked: Viewer.refresh()
    }

    component FileOrder: IconButton {
        id: orderButton

        readonly property string order: Options.fileOrders.find(
            (option) => option.value === Viewer.settings.fileOrder).text

        glyph: Icons.fileOrder
        text: Viewer.settings.reverseFileOrder ? qsTr("File order: %1, reversed").arg(order)
            : qsTr("File order: %1").arg(order)
        popupOpen: orderMenu.visible
        onClicked: orderMenu.visible ? orderMenu.close() : orderMenu.open()

        Menu {
            id: orderMenu
            y: orderButton.height + 6

            MenuLabel { text: qsTr("File order") }
            Instantiator {
                model: Options.fileOrders
                delegate: MenuItem {
                    required property var modelData

                    text: modelData.text
                    checked: Viewer.settings.fileOrder === modelData.value
                    onTriggered: Viewer.settings.fileOrder = modelData.value
                }
                onObjectAdded: (index, object) => orderMenu.insertItem(index + 1, object)
                onObjectRemoved: (index, object) => orderMenu.removeItem(object)
            }
            MenuSeparator {}
            MenuItem {
                text: qsTr("Reverse order")
                checked: Viewer.settings.reverseFileOrder
                onTriggered: Viewer.settings.reverseFileOrder = !Viewer.settings.reverseFileOrder
            }
        }
    }

    component Previous: IconButton {
        glyph: Icons.previous
        iconSize: 20
        color: Theme.text
        text: qsTr("Previous")
        onClicked: Viewer.previous()
    }

    component Next: IconButton {
        glyph: Icons.next
        iconSize: 20
        color: Theme.text
        text: qsTr("Next")
        onClicked: Viewer.next()
    }

    component Play: IconButton {
        readonly property bool paused: !Ui.player || Ui.player.paused

        enabled: Viewer.currentIsVideo
        glyph: paused ? Icons.play : Icons.pause
        iconSize: 20
        color: Theme.text
        text: paused ? qsTr("Play") : qsTr("Pause")
        onClicked: Ui.togglePlayback()
    }

    component Loop: IconButton {
        enabled: Viewer.currentIsVideo
        glyph: Ui.looping ? Icons.loop : Icons.playOnce
        iconSize: 18
        checked: enabled && Ui.looping
        text: Ui.looping ? qsTr("Disable video loop") : qsTr("Enable video loop")
        onClicked: Ui.looping = !Ui.looping
    }

    component FilmstripToggle: IconButton {
        glyph: Ui.filmstripVisible ? Icons.filmstripClose : Icons.filmstripOpen
        text: Ui.filmstripVisible ? qsTr("Hide filmstrip") : qsTr("Show filmstrip")
        onClicked: Ui.filmstripVisible = !Ui.filmstripVisible
    }

    component ViewMode: IconButton {
        glyph: Icons.continuous
        checked: Viewer.settings.viewMode === Settings.Continuous
        text: checked ? qsTr("Show one at a time") : qsTr("Show as continuous scroll")
        onClicked: Ui.toggleViewMode()
    }

    component AutoHide: IconButton {
        glyph: Viewer.settings.autoHideControls ? Icons.eye : Icons.eyeOff
        checked: Viewer.settings.autoHideControls
        text: checked ? qsTr("Disable unobtrusive controls") : qsTr("Enable unobtrusive controls")
        onClicked: Viewer.settings.autoHideControls = !Viewer.settings.autoHideControls
    }

    component Fullscreen: IconButton {
        glyph: Ui.fullscreen ? Icons.exitFullscreen : Icons.fullscreen
        text: Ui.fullscreen ? qsTr("Exit fullscreen") : qsTr("Fullscreen")
        onClicked: Ui.fullscreen = !Ui.fullscreen
    }

    component OpenSettings: IconButton {
        glyph: Icons.settings
        text: qsTr("Settings")
        onClicked: Ui.settingsWanted("settings")
    }

    component Counter: Text {
        text: (Viewer.index + 1) + "/" + Viewer.count
        color: Theme.muted
        font.pixelSize: 12
        font.weight: Font.Medium
    }

    component Divider: Rectangle {
        width: 1
        height: 18
        color: Theme.border
    }
}
