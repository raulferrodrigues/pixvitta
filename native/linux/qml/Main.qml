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
    visibility: Ui.fullscreen ? Window.FullScreen : Window.AutomaticVisibility
    // The window manager can leave fullscreen too.
    onVisibilityChanged: Ui.fullscreen = visibility === Window.FullScreen
    Component.onCompleted: Ui.pointer.window = window

    Connections {
        target: Ui
        function onFolderWanted() {
            folderDialog.currentFolder = Viewer.folderToBrowse()
            folderDialog.open()
        }
        function onWebWanted() { webDialog.open() }
        function onSignInWanted() { signInDialog.open() }
        function onSettingsWanted(page) { settingsDialog.show(page) }
        function onMenuWanted(mediaId, isVideo, item) {
            // Nothing is in it yet for a video from the web.
            if (isVideo && Viewer.web)
                return
            mediaMenu.mediaId = mediaId
            mediaMenu.isVideo = isVideo
            if (item)
                mediaMenu.popup(item, item.width / 2, item.height / 2)
            else
                mediaMenu.popup()
        }
    }

    // Its file may not be in the new collection.
    Connections {
        target: Viewer
        function onCollectionChanged() { mediaMenu.close() }
    }

    // Keys come here from whatever has the focus, unless that used them.
    // Popups keep theirs.
    Item {
        id: root
        anchors.fill: parent
        focus: true

        Keys.onPressed: (event) => {
            const modifiers = event.modifiers & ~Qt.KeypadModifier
            const plain = modifiers === Qt.NoModifier
            const control = modifiers === Qt.ControlModifier
            event.accepted = true
            if (control && event.key === Qt.Key_O)
                Ui.folderWanted()
            else if (control && event.key === Qt.Key_Comma)
                Ui.settingsWanted("settings")
            else if (control && event.key === Qt.Key_W)
                window.close()
            else if (event.text === "?")
                Ui.settingsWanted("shortcuts")
            else if (plain && (event.key === Qt.Key_F || event.key === Qt.Key_F11))
                Ui.fullscreen = !Ui.fullscreen
            else if (plain && event.key === Qt.Key_Escape) {
                // Back from a button reached with Tab, before anything else.
                if (root.Window.activeFocusItem !== root)
                    root.forceActiveFocus()
                else
                    Ui.fullscreen = false
            } else if (control && event.key === Qt.Key_R)
                Viewer.refresh()
            else if (Viewer.count === 0)
                event.accepted = false
            else if (plain && event.key === Qt.Key_Right)
                Viewer.next()
            else if (plain && event.key === Qt.Key_Left)
                Viewer.previous()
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
                leftMargin: layout.item ? layout.item.mediaLeft : 0
            }
            bottomInset: layout.item ? layout.item.mediaBottomInset : 0
            visible: Viewer.count > 0
        }

        Loader {
            id: layout
            anchors.fill: parent
            active: Viewer.count > 0
            source: Viewer.settings.layout === Settings.Immersive ? "ImmersiveLayout.qml" : "ClassicLayout.qml"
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
            anchors.horizontalCenter: parent.horizontalCenter
            y: start.active ? parent.height - height - 32 : (parent.height - height) / 2
            running: Viewer.loading
        }

        ErrorNotice {
            // The dialog says it itself.
            wanted: !webDialog.visible && !signInDialog.visible
            anchors {
                horizontalCenter: parent.horizontalCenter
                bottom: parent.bottom
                bottomMargin: 24 + media.bottomInset
            }
        }
    }

    MediaMenu { id: mediaMenu }

    SettingsDialog { id: settingsDialog }

    WebDialog { id: webDialog }

    SignInDialog { id: signInDialog }

    RateLimitDialog {}

    FolderDialog {
        id: folderDialog
        title: qsTr("Open Folder")
        onAccepted: Viewer.openUrl(selectedFolder)
    }
}
