import QtQuick
import QtQuick.Dialogs
import Pixvitta

Window {
    id: window

    width: 1180
    height: 760
    minimumWidth: 760
    minimumHeight: 480
    visible: true
    color: Theme.background
    title: Viewer.currentName || Viewer.title
    // The window manager can leave fullscreen too. A minimized window comes back
    // the way it was.
    onVisibilityChanged: {
        if (visibility !== Window.Minimized)
            Ui.fullscreen = visibility === Window.FullScreen
    }
    Component.onCompleted: Ui.pointer.window = window

    Connections {
        target: Ui
        function onFullscreenChanged() { Viewer.setFullscreen(window, Ui.fullscreen) }
        function onFolderWanted() { folderDialog.pick(false) }
        function onAnotherFolderWanted() { folderDialog.pick(true) }
        function onWebWanted() { webDialog.open() }
        function onSignInWanted() { signInDialog.open() }
        function onSettingsWanted(page) { settingsDialog.show(page) }
        // A menu opens in the item it is given, and needs one that still exists.
        function onMixMenuWanted(mix, item) {
            mixMenu.mix = mix
            if (item)
                mixMenu.popup(item, 8, item.height)
            else
                mixMenu.popup(window.contentItem)
        }
        function onMenuWanted(mediaId, isVideo, item) {
            mediaMenu.isLocal = Viewer.isLocal(mediaId)
            mediaMenu.mediaId = mediaId
            mediaMenu.isVideo = isVideo
            if (item)
                mediaMenu.popup(item, item.width / 2, item.height / 2)
            else
                mediaMenu.popup(window.contentItem)
        }
    }

    // Its file may not be in the new collection.
    Connections {
        target: Viewer
        function onCollectionChanged() { mediaMenu.close() }
    }

    // These also work while a dialog or a menu is open.
    Shortcut { sequence: "Ctrl+W"; context: Qt.ApplicationShortcut; onActivated: window.close() }
    Shortcut { sequence: "Ctrl+Q"; context: Qt.ApplicationShortcut; onActivated: Qt.quit() }
    Shortcut { sequence: "Ctrl+M"; context: Qt.ApplicationShortcut; onActivated: Viewer.minimize(window) }
    // As keys they would depend on what Shift makes of them on the user's
    // keyboard.
    Shortcut {
        // The second is where "+" needs no Shift.
        sequences: ["Ctrl+Shift+=", "Ctrl+Shift++"]
        context: Qt.ApplicationShortcut
        onActivated: ++Viewer.settings.interfaceZoom
    }
    Shortcut {
        sequence: "Ctrl+Shift+-"
        context: Qt.ApplicationShortcut
        onActivated: --Viewer.settings.interfaceZoom
    }
    Shortcut {
        // The second is where "0" needs Shift.
        sequences: ["Ctrl+Shift+0", "Ctrl+0"]
        context: Qt.ApplicationShortcut
        onActivated: Viewer.settings.interfaceZoom = 0
    }

    // Keys come here from whatever has the focus, unless that used them.
    // Popups keep theirs. The arrows, F, Escape and Space work with any
    // modifier held, as in the Electron app.
    Item {
        id: root
        width: window.width / Ui.scale
        height: window.height / Ui.scale
        scale: Ui.scale
        transformOrigin: Item.TopLeft
        focus: true

        Keys.onPressed: (event) => {
            const modifiers = event.modifiers & ~Qt.KeypadModifier
            const plain = modifiers === Qt.NoModifier
            const control = modifiers === Qt.ControlModifier
            // Keys a field has no use for don't act on the media either. While it
            // is read-only, it has no use for anything typed.
            const typing = root.Window.activeFocusItem instanceof TextInput
            event.accepted = true
            if (control && event.key === Qt.Key_O)
                Ui.folderWanted()
            else if (modifiers === (Qt.ControlModifier | Qt.ShiftModifier) && event.key === Qt.Key_O)
                Ui.anotherFolderWanted()
            else if (control && event.key === Qt.Key_B) {
                if (Viewer.opened)
                    Ui.sourcesVisible = !Ui.sourcesVisible
            }
            else if (control && event.key === Qt.Key_Comma)
                Ui.settingsWanted("settings")
            else if (event.text === "?" && !typing)
                Ui.settingsWanted("shortcuts")
            else if ((event.key === Qt.Key_F && (!typing || control)) || (plain && event.key === Qt.Key_F11)) {
                // Held, it would enter and leave fullscreen over and over.
                if (!event.isAutoRepeat)
                    Ui.fullscreen = !Ui.fullscreen
            } else if (event.key === Qt.Key_Escape) {
                // Back from a button reached with Tab, before anything else.
                if (root.Window.activeFocusItem !== root)
                    root.forceActiveFocus()
                else
                    Ui.fullscreen = false
            } else if (control && event.key === Qt.Key_R)
                Viewer.refresh()
            else if (Viewer.count === 0 || typing)
                event.accepted = false
            else if (event.key === Qt.Key_Right)
                Viewer.next()
            else if (event.key === Qt.Key_Left)
                Viewer.previous()
            // Without Num Lock it is Insert.
            else if (event.modifiers === Qt.KeypadModifier && (event.key === Qt.Key_0 || event.key === Qt.Key_Insert)) {
                if (!Viewer.canSort && !event.isAutoRepeat)
                    Viewer.download(Viewer.currentId)
            }
            else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && modifiers === Qt.ShiftModifier))
                Ui.menuWanted(Viewer.currentId, Viewer.currentIsVideo, media)
            else
                event.accepted = media.pressKey(event)
        }

        MediaArea {
            id: media
            anchors {
                fill: parent
                topMargin: layout.item ? layout.item.mediaTop : 0
                leftMargin: layout.x + (layout.item ? layout.item.mediaLeft : 0)
                rightMargin: Ui.downloadsWidth
            }
            bottomInset: layout.item ? layout.item.mediaBottomInset : 0
            visible: Viewer.count > 0
        }

        // Down the left side in either layout. The classic top bar is above it,
        // or over it while that fades.
        Loader {
            id: sources

            readonly property bool barOver: !layout.immersive && Viewer.settings.autoHideControls && layout.active

            y: layout.active && !layout.immersive && !barOver ? Theme.topBarHeight : 0
            width: root.width > 960 ? 268 : 232
            height: parent.height - y
            active: Viewer.opened && Ui.sourcesVisible
            sourceComponent: SourcesPanel { topInset: sources.barOver ? Theme.topBarHeight : 0 }

            Binding {
                target: Ui
                property: "sourcesWidth"
                value: sources.active ? sources.width : 0
            }
        }

        // The same down the right side.
        Loader {
            id: downloads
            anchors.right: parent.right
            y: sources.y
            width: 248
            height: parent.height - y
            active: layout.active && Ui.downloadsVisible
            sourceComponent: DownloadsPanel {}

            Binding {
                target: Ui
                property: "downloadsWidth"
                value: downloads.active ? downloads.width : 0
            }
        }

        Loader {
            id: layout

            readonly property bool immersive: Viewer.settings.layout === Settings.Immersive

            anchors.fill: parent
            anchors.leftMargin: immersive ? Ui.sourcesWidth : 0
            anchors.rightMargin: immersive ? Ui.downloadsWidth : 0
            active: Viewer.count > 0
            source: immersive ? "ImmersiveLayout.qml" : "ClassicLayout.qml"
        }

        // Not while what the app was started with is still being loaded.
        Loader {
            id: start

            property bool waiting: Viewer.loading

            anchors.fill: parent
            active: !Viewer.opened && !waiting
            source: "StartScreen.qml"

            Connections {
                target: Viewer
                enabled: start.waiting
                function onLoadingChanged() { start.waiting = false }
            }
            // Only what is being read at the start counts.
            Component.onCompleted: waiting = Viewer.loading
        }

        Column {
            anchors.centerIn: parent
            visible: Viewer.opened && Viewer.count === 0
            spacing: 16

            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: qsTr("No images or videos in “%1”.").arg(Viewer.title)
                textFormat: Text.PlainText
                color: Theme.state
                font.pixelSize: 16
            }
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 8

                PrimaryButton {
                    glyph: Icons.folderOpen
                    text: qsTr("Open Folder")
                    onClicked: Ui.folderWanted()
                }
                PrimaryButton {
                    glyph: Icons.web
                    iconSize: 18
                    text: qsTr("Open from the web")
                    onClicked: Ui.webWanted()
                }
            }
        }

        Spinner {
            x: Ui.sourcesWidth + (parent.width - Ui.sourcesWidth - Ui.downloadsWidth - width) / 2
            y: start.active ? parent.height - height - 32 : (parent.height - height) / 2
            running: Viewer.loading
        }

        ErrorNotice {
            // The dialog or the panel says it itself.
            wanted: !webDialog.visible && !signInDialog.visible && !sources.active
            anchors {
                horizontalCenter: parent.horizontalCenter
                bottom: parent.bottom
                bottomMargin: 24 + media.bottomInset
            }
        }
    }

    MediaMenu { id: mediaMenu }

    MixMenu { id: mixMenu }

    SettingsDialog { id: settingsDialog }

    WebDialog { id: webDialog }

    SignInDialog { id: signInDialog }

    ReplaceDialog {}

    RateLimitDialog {}

    FolderDialog {
        id: folderDialog

        property bool adds: false

        function pick(another) {
            adds = another
            currentFolder = Viewer.folderToBrowse()
            open()
        }

        title: adds ? qsTr("Add Folder") : qsTr("Open Folder")
        onAccepted: adds ? Viewer.addUrl(selectedFolder) : Viewer.openUrl(selectedFolder)
    }
}
