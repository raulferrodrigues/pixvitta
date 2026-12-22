import QtQuick
import Pixvitta

// The media fills the window and the controls float over it in separate
// zones. With unobtrusive controls on, each zone fades on its own and comes
// back when the pointer is near it.
Item {
    id: layout

    // Too narrow for both groups of buttons at the top.
    readonly property bool narrow: width < 700
    // Panels on both sides leave room for the buttons only.
    readonly property bool tight: width < 400
    readonly property bool autoHide: Viewer.settings.autoHideControls
    // Where this layout wants the media.
    readonly property real mediaTop: 0
    readonly property real mediaLeft: 0
    readonly property real mediaBottomInset: Ui.filmstripVisible ? tray.height : 0

    RevealZone {
        id: tray
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: 92
        visible: Ui.filmstripVisible
        autoHide: layout.autoHide

        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0; color: "transparent" }
                GradientStop { position: 1; color: "#b3000000" }
            }
        }
        Loader {
            anchors.fill: parent
            active: tray.visible
            sourceComponent: Filmstrip { horizontal: true }
        }
    }

    RevealZone {
        id: titleZone
        anchors {
            top: parent.top
            left: parent.left
            margins: 10
        }
        width: title.width + 20
        height: 36
        autoHide: layout.autoHide

        Panel {}
        Row {
            id: title
            anchors.centerIn: parent
            spacing: 8

            FlavorBadge {
                id: badge
                visible: !Build.stable && !layout.tight
                anchors.verticalCenter: parent.verticalCenter
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                visible: !layout.tight
                width: Math.min(implicitWidth, layout.width - (layout.narrow ? 0 : actionsZone.width) - titleTools.width - counter.width
                                               - (origin.visible ? origin.width + 8 : 0)
                                               - (badge.visible ? badge.width + 8 : 0) - 80)
                text: Viewer.title
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: 12
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            ControlButtons.Origin {
                id: origin
                visible: Viewer.origin !== "" && !layout.tight
                anchors.verticalCenter: parent.verticalCenter
                showText: layout.width >= 900
            }
            ControlButtons.Counter {
                id: counter
                visible: !layout.tight
                anchors.verticalCenter: parent.verticalCenter
            }
            Row {
                id: titleTools
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                ControlButtons.Divider { visible: !layout.tight; anchors.verticalCenter: parent.verticalCenter }
                Item { visible: !layout.tight; width: 5; height: 1 }
                ControlButtons.OpenFolder {}
                ControlButtons.OpenWeb {}
                ControlButtons.Recents {}
                ControlButtons.Sources {}
                ControlButtons.Refresh {}
                ControlButtons.DownloadAll {}
                ControlButtons.FileOrder {}
            }
        }
    }

    RevealZone {
        id: actionsZone
        anchors {
            top: parent.top
            right: parent.right
            margins: 10
            topMargin: layout.narrow ? 54 : 10
        }
        width: actions.width + 12
        height: 36
        autoHide: layout.autoHide

        Panel {}
        Row {
            id: actions
            anchors.centerIn: parent
            spacing: 8

            Row {
                id: mediaTools
                visible: Viewer.currentIsVideo || !Viewer.canSort
                spacing: 2

                ControlButtons.Play { visible: Viewer.currentIsVideo; iconSize: 17; color: Theme.muted }
                ControlButtons.Loop { visible: Viewer.currentIsVideo; iconSize: 17 }
                ControlButtons.DownloadItem {}
            }
            ControlButtons.Divider {
                visible: mediaTools.visible
                anchors.verticalCenter: parent.verticalCenter
            }
            Row {
                spacing: 2

                ControlButtons.FilmstripToggle {}
                ControlButtons.ViewMode {}
                ControlButtons.AutoHide {}
                ControlButtons.DownloadsToggle {}
            }
            ControlButtons.Divider { anchors.verticalCenter: parent.verticalCenter }
            Row {
                spacing: 2

                ControlButtons.OpenSettings {}
                ControlButtons.Fullscreen {}
            }
        }
    }

    // Tall bands, so the buttons come back anywhere along the side.
    RevealZone {
        anchors {
            top: parent.top
            left: parent.left
            bottom: parent.bottom
            topMargin: 56
            bottomMargin: 112
        }
        width: 64
        autoHide: layout.autoHide

        ControlButtons.Previous {
            anchors.centerIn: parent
            width: 40
            height: 40
            radius: 20
            fill: Theme.overlay
            outline: Theme.border
        }
    }
    RevealZone {
        anchors {
            top: parent.top
            right: parent.right
            bottom: parent.bottom
            topMargin: 56
            bottomMargin: 112
            // Leaves the continuous view's scrollbar free.
            rightMargin: Viewer.settings.viewMode === Settings.Continuous ? 10 : 0
        }
        width: 64
        autoHide: layout.autoHide

        ControlButtons.Next {
            anchors.centerIn: parent
            width: 40
            height: 40
            radius: 20
            fill: Theme.overlay
            outline: Theme.border
        }
    }

    component Panel: Rectangle {
        anchors.fill: parent
        radius: 10
        color: Theme.overlay
        border.color: Theme.borderSubtle

        // Keeps clicks between the buttons from reaching the media.
        MouseArea { anchors.fill: parent }
    }
}
