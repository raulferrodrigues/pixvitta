import QtQuick
import Pixvitta

// Over an item from the web while it is `running`, as its file takes a while:
// a spinner over the item's thumbnail, blurred. An item that is there almost
// at once doesn't show it.
Item {
    id: overlay

    property string mediaId
    property bool isVideo: false
    property bool running: false

    clip: true
    visible: running && !delay.running

    Timer {
        id: delay
        interval: 120
        running: overlay.running
    }

    ImageItem {
        anchors.fill: parent
        source: overlay.running ? overlay.mediaId : ""
        video: overlay.isVideo
        thumbnailOnly: true
        cover: true
        opacity: 0.3
        // Blurred by drawing it tiny and scaling that up. Qt has a real blur
        // from 6.5.
        layer.enabled: overlay.visible
        layer.smooth: true
        layer.textureSize: Qt.size(20, 14)
    }
    Rectangle {
        anchors.fill: parent
        color: "#7a05070a"
    }
    Spinner {
        anchors.centerIn: parent
        running: overlay.running
    }
}
