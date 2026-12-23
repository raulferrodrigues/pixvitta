import QtQuick
import QtQuick.Templates as T
import Pixvitta

// The buttons both layouts are made of, used as ControlButtons.OpenFolder and
// so on. A layout only places and sizes them.
QtObject {
    component OpenFolder: IconButton {
        glyph: Icons.folderOpen
        text: qsTr("Open folder")
        onClicked: Ui.folderWanted()
    }

    component OpenWeb: IconButton {
        glyph: Icons.web
        text: qsTr("Open from the web")
        onClicked: Ui.webWanted()
    }

    component Recents: IconButton {
        id: recentButton

        glyph: Icons.recent
        text: qsTr("Recent sources")
        popupOpen: recentMenu.visible
        onClicked: recentMenu.visible ? recentMenu.close() : recentMenu.open()

        Menu {
            id: recentMenu
            y: recentButton.height + 6

            MenuLabel { text: qsTr("Recent sources") }
            Instantiator {
                model: Viewer.recents
                delegate: MenuItem {
                    required property var modelData
                    required property int index

                    text: modelData.title
                    checked: modelData.open
                    onTriggered: Viewer.openRecent(index)
                }
                onObjectAdded: (index, object) => recentMenu.insertItem(index + 1, object)
                onObjectRemoved: (index, object) => recentMenu.removeItem(object)
            }
        }
    }

    component Sources: IconButton {
        id: sources

        readonly property int count: Viewer.sources.length
        readonly property string verb: Ui.sourcesVisible ? qsTr("Hide sources") : qsTr("Show sources")
        readonly property string counted: count > 1 ? qsTr("%1 (%2)").arg(verb).arg(count) : verb

        glyph: Icons.layers
        checked: Ui.sourcesVisible
        text: Viewer.failedSources > 0 ? qsTr("%1, %2 failed").arg(counted).arg(Viewer.failedSources) : counted
        onClicked: Ui.sourcesVisible = !Ui.sourcesVisible

        Rectangle {
            anchors {
                right: parent.right
                bottom: parent.bottom
                margins: -4
            }
            visible: sources.count > 1
            width: Math.max(15, number.implicitWidth + 8)
            height: 15
            radius: 7.5
            color: Viewer.failedSources > 0 ? Theme.alert : Theme.accent
            border.color: Theme.popup

            Text {
                id: number
                anchors.centerIn: parent
                text: sources.count
                color: "#0c0e0f"
                font.pixelSize: 10
                font.weight: Font.Bold
            }
        }
    }

    component Refresh: IconButton {
        glyph: Icons.refresh
        text: qsTr("Refresh source")
        onClicked: Viewer.refresh()
    }

    // Not in a mix that has a folder too, as it would come and go with the
    // items.
    component DownloadItem: IconButton {
        id: downloadItem

        readonly property int downloadState: Viewer.downloads.stateOf(Viewer.currentId, Viewer.downloads.revision)
        readonly property bool busy: downloadState === Downloads.Queued || downloadState === Downloads.Active

        visible: !Viewer.canSort
        enabled: !busy
        glyph: busy ? "" : downloadState === Downloads.Complete ? Icons.check
            : downloadState === Downloads.Failed ? Icons.alert : Icons.download
        text: busy ? qsTr("Downloading media")
            : downloadState === Downloads.Complete ? qsTr("Download complete")
            : downloadState === Downloads.Failed ? qsTr("Download failed. Try again") : qsTr("Download media to Downloads")
        onClicked: Viewer.download(Viewer.currentId)

        BusyIcon {
            anchors.centerIn: parent
            running: downloadItem.busy
        }
    }

    component DownloadAll: IconButton {
        visible: Viewer.canDownloadAll
        enabled: !Viewer.downloads.wholeCollection
        glyph: Icons.folderDown
        text: qsTr("Download collection")
        onClicked: Viewer.downloadAll()
    }

    component DownloadsToggle: IconButton {
        visible: Viewer.downloads.count > 0
        glyph: Ui.downloadsVisible ? Icons.panelRightClose : Icons.panelRightOpen
        checked: Ui.downloadsVisible
        text: Ui.downloadsVisible ? qsTr("Hide downloads") : qsTr("Show downloads")
        onClicked: Ui.downloadsVisible = !Ui.downloadsVisible
    }

    component FileOrder: IconButton {
        id: orderButton

        readonly property string order: Options.fileOrders.find(
            (option) => option.value === Viewer.settings.fileOrder).text

        visible: Viewer.canSort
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
        text: Updates.pending ? qsTr("Settings, update available") : qsTr("Settings")
        onClicked: Ui.settingsWanted(Updates.pending ? "updates" : "settings")

        Rectangle {
            visible: Updates.pending
            anchors {
                right: parent.right
                top: parent.top
                margins: 3
            }
            width: 10
            height: 10
            radius: 5
            color: Theme.accent
            border.width: 2
            border.color: Theme.background
        }
    }

    component Counter: DigitText {
        text: (Viewer.index + 1) + "/" + Viewer.count
        color: Theme.muted
        font.pixelSize: 12
        font.weight: Font.Medium
    }

    // Where a collection from the web is from, and a link to it.
    component Origin: T.AbstractButton {
        id: origin

        property bool showText: true

        visible: Viewer.origin !== ""
        implicitWidth: contentItem.implicitWidth + 14
        implicitHeight: 22
        focusPolicy: Qt.TabFocus
        hoverEnabled: true
        text: Viewer.origin
        Accessible.description: qsTr("Open source in browser")
        onClicked: Viewer.openOrigin()
        Keys.onReturnPressed: click()
        Keys.onEnterPressed: click()

        HoverHandler { cursorShape: Qt.PointingHandCursor }

        background: Rectangle {
            radius: height / 2
            color: Theme.controlMuted
            border.color: origin.hovered ? Theme.controlBorder : Theme.border

            FocusRing { visible: origin.visualFocus; radius: parent.radius + gap }
        }
        contentItem: Item {
            implicitWidth: originRow.implicitWidth

            Row {
                id: originRow
                anchors.centerIn: parent
                spacing: 5

                Text {
                    id: originText
                    visible: origin.showText
                    text: origin.text
                    color: origin.hovered ? Theme.text : Theme.muted
                    font.pixelSize: 11
                }
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    glyph: Icons.externalLink
                    size: 12
                    color: originText.color
                }
            }
        }
        ToolTip {
            text: qsTr("Open source in browser")
            delay: 600
            visible: origin.hovered && !origin.pressed
        }
    }

    component Divider: Rectangle {
        width: 1
        height: 18
        color: Theme.border
    }
}
