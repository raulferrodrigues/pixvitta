import QtQuick
import Pixvitta

// A top bar with the controls in it and the filmstrip in a column on the
// left. With unobtrusive controls on, the media fills the window and the bar
// fades until the pointer reaches it.
Item {
    id: layout

    readonly property bool autoHide: Viewer.settings.autoHideControls
    // Where this layout wants the media.
    readonly property real mediaTop: autoHide ? 0 : bar.height
    readonly property real mediaLeft: Ui.sourcesWidth + (filmstrip.visible ? filmstrip.width : 0)
    readonly property real mediaBottomInset: 0

    Rectangle {
        id: filmstrip
        anchors {
            top: layout.autoHide ? parent.top : bar.bottom
            left: parent.left
            leftMargin: Ui.sourcesWidth
            bottom: parent.bottom
        }
        visible: Ui.filmstripVisible
        width: Ui.filmstripWidth
        color: Theme.background

        Loader {
            anchors.fill: parent
            anchors.rightMargin: 1
            active: filmstrip.visible
            sourceComponent: Filmstrip {}
        }
        Rectangle {
            anchors {
                top: parent.top
                right: parent.right
                bottom: parent.bottom
            }
            width: 1
            color: Theme.borderSubtle
        }
        MouseArea {
            property real held

            anchors {
                top: parent.top
                bottom: parent.bottom
                horizontalCenter: parent.right
            }
            width: 12
            cursorShape: Qt.SplitHCursor
            onPressed: (mouse) => held = mouse.x
            onPositionChanged: (mouse) => {
                const at = mapToItem(filmstrip, mouse.x - held + width / 2, 0).x
                Ui.filmstripWidth = Math.max(128, Math.min(320, Math.round(at)))
            }
        }
    }

    RevealZone {
        id: bar
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
        }
        height: Theme.topBarHeight
        autoHide: layout.autoHide
        revealedOpacity: activeFocus || Ui.menuOpen ? 1 : 0.5
        margin: 0

        Rectangle {
            anchors.fill: parent
            color: Theme.background

            Rectangle {
                anchors {
                    left: parent.left
                    right: parent.right
                    bottom: parent.bottom
                }
                height: 1
                color: Theme.borderSubtle
            }
        }

        Row {
            id: start
            anchors {
                left: parent.left
                leftMargin: 10
                verticalCenter: parent.verticalCenter
            }
            spacing: 2

            ControlButtons.FilmstripToggle {}
            Item { width: 8; height: 1 }
            FlavorBadge {
                id: badge
                visible: !Build.stable && layout.width >= 900
                anchors.verticalCenter: parent.verticalCenter
            }
            Item { width: 8; height: 1; visible: badge.visible }
            ControlButtons.Origin {
                anchors.verticalCenter: parent.verticalCenter
                showText: layout.width >= 900
            }
            Item { width: 8; height: 1; visible: Viewer.origin !== "" }
            ControlButtons.Divider { anchors.verticalCenter: parent.verticalCenter }
            Item { width: 4; height: 1 }
            ControlButtons.OpenFolder {}
            ControlButtons.OpenWeb {}
            ControlButtons.Recents {}
            ControlButtons.Sources {}
            ControlButtons.Refresh {}
            ControlButtons.DownloadItem {}
            ControlButtons.DownloadAll {}
        }

        // Centred over the media, unless the sides leave no room there.
        Row {
            id: transport

            readonly property real wanted: (layout.mediaLeft + parent.width - Ui.downloadsWidth - width) / 2

            x: Math.round(Math.max(start.x + start.width + 12, Math.min(end.x - width - 12, wanted)))
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10

            ControlButtons.FileOrder {
                width: 32
                height: 32
                anchors.verticalCenter: parent.verticalCenter
            }
            Row {
                spacing: 2

                ControlButtons.Previous { width: 36; height: 34 }
                ControlButtons.Play {
                    width: 36
                    height: 34
                    opacity: enabled ? 1 : 0.16
                    fill: Theme.control
                    outline: Theme.controlBorder
                }
                ControlButtons.Next { width: 36; height: 34 }
            }
            ControlButtons.Loop {
                width: 32
                height: 32
                opacity: enabled ? 1 : 0.16
                anchors.verticalCenter: parent.verticalCenter
            }
        }

        Row {
            id: end
            anchors {
                right: parent.right
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            spacing: 2

            ControlButtons.Counter { anchors.verticalCenter: parent.verticalCenter }
            Item { width: 6; height: 1 }
            ControlButtons.Divider { anchors.verticalCenter: parent.verticalCenter }
            Item { width: 4; height: 1 }
            ControlButtons.ViewMode {}
            ControlButtons.Fullscreen {}
            ControlButtons.AutoHide {}
            ControlButtons.DownloadsToggle {}
            Item { width: 4; height: 1 }
            ControlButtons.Divider { anchors.verticalCenter: parent.verticalCenter }
            Item { width: 4; height: 1 }
            ControlButtons.OpenSettings {}
        }
    }
}
