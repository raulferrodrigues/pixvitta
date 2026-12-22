import QtQuick
import QtQuick.Effects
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
        // Keeps the blur's faded edges out of sight.
        anchors.margins: -24
        source: overlay.running ? overlay.mediaId : ""
        video: overlay.isVideo
        thumbnailOnly: true
        cover: true
        opacity: 0.3
        layer.enabled: overlay.visible
        layer.effect: MultiEffect {
            autoPaddingEnabled: false
            blurEnabled: true
            blur: 1
            blurMax: 44
            saturation: -0.3
        }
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
