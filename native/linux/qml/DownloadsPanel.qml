import QtQuick
import Pixvitta

// What is being saved, down the right side.
Rectangle {
    id: panel

    color: Theme.background

    // Under everything, so clicks between the rows don't reach the media.
    MouseArea { anchors.fill: parent }

    Rectangle {
        width: 1
        height: parent.height
        color: Theme.borderSubtle
    }

    ScrollArea {
        id: scroll
        anchors.fill: parent
        minimum: list.originY
        maximum: Math.max(minimum, list.originY + list.contentHeight - list.height)
        position: list.contentY
        onMoved: (position) => list.contentY = position
    }

    ListView {
        id: list
        anchors.fill: parent
        // ScrollArea scrolls it; a drag must not.
        interactive: false
        clip: true
        model: Viewer.downloads
        Accessible.role: Accessible.List
        Accessible.name: qsTr("Downloads")

        // Off rather than instant, which would leave a removed row in the list.
        remove: Transition {
            enabled: !Ui.desktop.lessMotion
            NumberAnimation { property: "opacity"; to: 0; duration: 180 }
        }
        removeDisplaced: Transition {
            enabled: !Ui.desktop.lessMotion
            NumberAnimation { property: "y"; duration: 180; easing.type: Easing.OutCubic }
        }

        delegate: Item {
            id: row

            required property string mediaId
            required property string name
            required property int state

            width: list.width
            height: 54
            Accessible.role: Accessible.ListItem
            Accessible.name: name

            Rectangle {
                id: thumbnail
                x: 14
                width: 38
                height: 38
                radius: 5
                anchors.verticalCenter: parent.verticalCenter
                color: Theme.panel

                ImageItem {
                    anchors.fill: parent
                    source: row.mediaId
                    thumbnailOnly: true
                    cover: true
                    radius: 5
                }
            }
            Text {
                anchors {
                    left: thumbnail.right
                    leftMargin: 8
                    right: badge.left
                    rightMargin: 8
                    verticalCenter: parent.verticalCenter
                }
                text: row.name
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: 11
                elide: Text.ElideRight

                HoverHandler { id: hover }
                ToolTip {
                    text: row.name
                    delay: 600
                    visible: hover.hovered && parent.truncated
                }
            }
            DownloadBadge {
                id: badge
                anchors {
                    right: parent.right
                    rightMargin: 14
                    verticalCenter: parent.verticalCenter
                }
                size: 22
                downloadState: row.state
            }
            Rectangle {
                anchors {
                    left: parent.left
                    right: parent.right
                    bottom: parent.bottom
                    leftMargin: 7
                    rightMargin: 7
                }
                height: 1
                color: Theme.borderSubtle
            }
        }
    }

    ScrollBar {
        anchors {
            top: parent.top
            right: parent.right
            bottom: parent.bottom
        }
        position: scroll.position
        minimum: scroll.minimum
        maximum: scroll.maximum
        view: panel.height
        onMoved: (position) => scroll.scrollTo(position, false)
    }
}
