import QtQuick
import Pixvitta

// Thumbnails of the open folder, with the current file centred: a column
// with square tiles as wide as it allows, or a row that is `horizontal`.
Item {
    id: strip

    property bool horizontal: false
    readonly property real gap: 10
    // The column leaves room for its scrollbar on the left.
    readonly property real tile: horizontal ? height - 2 * gap : width - bar.width - 2 * gap

    ScrollArea {
        id: scroll
        anchors.fill: parent
        horizontal: strip.horizontal
        minimum: (horizontal ? list.originX : list.originY) - strip.gap
        maximum: Math.max(minimum, horizontal ? list.originX + list.contentWidth + strip.gap - list.width
                                              : list.originY + list.contentHeight + strip.gap - list.height)
        position: horizontal ? list.contentX : list.contentY
        onMoved: (position) => {
            if (horizontal)
                list.contentX = position
            else
                list.contentY = position
        }
    }

    ListView {
        id: list

        function centre() {
            scroll.stop()
            forceLayout()
            positionViewAtIndex(Viewer.index, ListView.Center)
        }

        anchors.fill: parent
        orientation: strip.horizontal ? ListView.Horizontal : ListView.Vertical
        topMargin: strip.horizontal ? 0 : strip.gap
        bottomMargin: topMargin
        leftMargin: strip.horizontal ? strip.gap : 0
        rightMargin: leftMargin
        spacing: strip.gap
        // ScrollArea scrolls it; a drag must not.
        interactive: false
        clip: true
        cacheBuffer: 4 * strip.tile
        model: Viewer.files
        onHeightChanged: centre()
        onWidthChanged: centre()
        Component.onCompleted: centre()

        Connections {
            target: Viewer
            function onCurrentChanged() { list.centre() }
        }

        // As wide as the list, as the list places it itself.
        delegate: Item {
            id: cell

            required property int index
            required property string mediaId
            required property string name
            required property string source
            required property bool isVideo

            width: strip.horizontal ? strip.tile : list.width
            height: strip.horizontal ? list.height : strip.tile

            Tile {
                x: strip.horizontal ? 0 : bar.width + strip.gap
                y: strip.horizontal ? strip.gap : 0
                width: strip.tile
                height: strip.tile
                index: cell.index
                mediaId: cell.mediaId
                name: cell.source !== "" ? cell.name + " · " + cell.source : cell.name
                isVideo: cell.isVideo
            }
        }
    }

    ScrollBar {
        id: bar
        visible: !strip.horizontal
        anchors {
            top: parent.top
            left: parent.left
            bottom: parent.bottom
        }
        position: scroll.position
        minimum: scroll.minimum
        maximum: scroll.maximum
        view: strip.height
        onMoved: (position) => scroll.scrollTo(position, false)
    }

    component Tile: Item {
        id: tile

        required property int index
        required property string mediaId
        required property string name
        required property bool isVideo
        readonly property bool current: index === Viewer.index

        Accessible.role: Accessible.Button
        Accessible.name: name

        Rectangle {
            anchors.fill: parent
            radius: 8
            color: mouse.containsMouse ? Theme.panelHover : Theme.panel
        }
        Column {
            anchors.centerIn: parent
            visible: picture.status === ImageItem.Failed
            spacing: 6

            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                glyph: tile.isVideo ? Icons.film : Icons.image
                size: 20
                color: Theme.section
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: tile.isVideo ? qsTr("Video") : qsTr("Image")
                color: Theme.section
                font.pixelSize: 10
                font.weight: Font.DemiBold
                font.capitalization: Font.AllUppercase
                font.letterSpacing: 0.8
            }
        }
        ImageItem {
            id: picture
            anchors.fill: parent
            anchors.margins: 0.5
            source: tile.mediaId
            video: tile.isVideo
            thumbnailOnly: true
            cover: true
            radius: 7.5
        }
        // Also smooths the picture's corners.
        Rectangle {
            anchors.fill: parent
            radius: 8
            color: "transparent"
            border.color: mouse.containsMouse ? Theme.tileBorderHover : Theme.tileBorder
        }
        Rectangle {
            anchors {
                right: parent.right
                bottom: parent.bottom
                margins: 6
            }
            visible: tile.isVideo && picture.status === ImageItem.Ready
            width: 22
            height: 22
            radius: 6
            color: "#a0000000"
            border.color: "#26ffffff"

            Icon {
                anchors.centerIn: parent
                glyph: Icons.film
                size: 14
            }
        }
        DownloadBadge {
            anchors {
                right: parent.right
                top: parent.top
                margins: 6
            }
            size: 22
            downloadState: Viewer.downloads.stateOf(tile.mediaId, Viewer.downloads.revision)
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -border.width
            visible: tile.current && Viewer.settings.glowEffects
            radius: 17
            color: "transparent"
            border.width: 9
            border.color: Theme.glow
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -4
            visible: tile.current
            radius: 12
            color: "transparent"
            border.width: 2
            border.color: Theme.accent
        }

        MouseArea {
            id: mouse

            property bool touch: false

            anchors.fill: parent
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: (event) => {
                if (event.button === Qt.RightButton)
                    Ui.menuWanted(tile.mediaId, tile.isVideo, null)
                else if (!scroll.caught)
                    Viewer.index = tile.index
            }
            // A finger held still has no other button. Only the press tells it
            // from a mouse.
            onPressed: (event) => touch = event.source !== Qt.MouseEventNotSynthesized
            onPressAndHold: (event) => {
                event.accepted = touch
                if (event.accepted)
                    Ui.menuWanted(tile.mediaId, tile.isVideo, tile)
            }
        }
        Loader {
            anchors.fill: parent
            active: mouse.containsMouse && !Ui.menuOpen
            sourceComponent: ToolTip {
                text: tile.name
                delay: 600
                visible: true
            }
        }
    }
}
