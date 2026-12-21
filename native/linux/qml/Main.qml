import QtQuick
import Pixvitta

Window {
    id: window

    required property MediaFolder folder

    // How far J and L move a video.
    readonly property int seekSeconds: 5

    width: 1280
    height: 800
    visible: true
    color: "black"
    title: folder.count > 0 ? folder.name + " - Pixvitta" : "Pixvitta"

    ImageItem {
        id: image
        anchors.fill: parent
        visible: !window.folder.isVideo
        source: window.folder.count > 0 && !window.folder.isVideo ? window.folder.pathId : ""

        // Ctrl and the wheel zoom at the pointer. Once zoomed in, the wheel
        // and dragging pan, as in the Electron app.
        MouseArea {
            property point start

            anchors.fill: parent
            cursorShape: image.zoomed ? (pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor) : Qt.ArrowCursor

            onWheel: (wheel) => {
                // A touchpad scrolls in phases; a slow scroll can round its
                // pixels to nothing, which must not count as a wheel turn.
                const touchpad = wheel.phase !== Qt.NoScrollPhase
                    || wheel.pixelDelta.x !== 0 || wheel.pixelDelta.y !== 0
                // A wheel notch pans 120 pixels.
                let delta = touchpad ? wheel.pixelDelta : wheel.angleDelta
                // Shift turns a plain wheel sideways, with Ctrl too.
                if (delta.x === 0 && (wheel.modifiers & Qt.ShiftModifier))
                    delta = Qt.point(delta.y, 0)
                if (wheel.modifiers & Qt.ControlModifier) {
                    if (touchpad)
                        image.touchpadZoom(delta.y, wheel.x, wheel.y)
                    else
                        image.wheelZoom(delta.y / 120, wheel.x, wheel.y)
                    // Sideways still pans.
                    image.panBy(delta.x, 0)
                } else if (image.zoomed) {
                    image.panBy(delta.x, delta.y)
                } else {
                    wheel.accepted = false
                }
            }
            onPressed: (mouse) => {
                mouse.accepted = image.zoomed
                start = Qt.point(mouse.x, mouse.y)
                image.startDrag()
            }
            onPositionChanged: (mouse) => image.dragBy(mouse.x - start.x, mouse.y - start.y)

            // Qt 6.4 reports the scale since the pinch began. Start at 1
            // because the first update can already include a zoom.
            PinchHandler {
                property real lastScale: 1

                target: null
                onActiveChanged: lastScale = 1
                onActiveScaleChanged: {
                    if (active)
                        image.zoomBy(activeScale / lastScale, centroid.position.x, centroid.position.y)
                    lastScale = activeScale
                }
            }
        }
    }

    VideoItem {
        id: video
        anchors.fill: parent
        // Hides after the player has stopped, not before: hiding ends a drag
        // on the seek bar, which would set the video playing again.
        visible: source !== ""
        source: window.folder.isVideo ? window.folder.pathId : ""

        VideoControls {
            anchors.fill: parent
            anchors.bottomMargin: bar.height
            player: video
        }
    }

    Text {
        anchors.centerIn: parent
        visible: window.folder.count === 0
        text: "No images or videos in this folder"
        color: "#aaaaaa"
        font.pixelSize: 18
    }

    Rectangle {
        id: bar
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: 44
        color: "#b0000000"
        visible: window.folder.count > 0

        Row {
            anchors.centerIn: parent
            spacing: 24

            BarButton {
                label: "Previous"
                onClicked: window.folder.previous()
            }
            BarButton {
                label: "Next"
                onClicked: window.folder.next()
            }
        }

        Text {
            anchors {
                left: parent.left
                leftMargin: 16
                verticalCenter: parent.verticalCenter
            }
            text: (window.folder.index + 1) + " / " + window.folder.count + "   " + window.folder.name
            color: "white"
            font.pixelSize: 14
        }
    }

    component BarButton: Text {
        id: button

        property string label
        signal clicked

        text: label
        color: enabled ? "white" : "#666666"
        font.pixelSize: 15

        // A disabled item also disables this area.
        MouseArea {
            anchors.fill: parent
            anchors.margins: -8
            onClicked: button.clicked()
        }
    }

    Item {
        focus: true
        Keys.onPressed: (event) => {
            // Ctrl alone, on either the main keys or the keypad.
            const modifiers = event.modifiers & ~(Qt.KeypadModifier | Qt.ShiftModifier)
            const videoKeys = modifiers === Qt.NoModifier && window.folder.isVideo
            const zoomKeys = (event.modifiers & ~Qt.KeypadModifier) === Qt.ControlModifier
                && !window.folder.isVideo
            if (event.key === Qt.Key_Right) {
                window.folder.next()
            } else if (event.key === Qt.Key_Left) {
                window.folder.previous()
            } else if (event.key === Qt.Key_Space && window.folder.isVideo) {
                video.paused = !video.paused
            } else if (videoKeys && event.key === Qt.Key_K) {
                video.paused = !video.paused
            } else if (videoKeys && event.key === Qt.Key_J) {
                video.seekBy(-window.seekSeconds)
            } else if (videoKeys && event.key === Qt.Key_L) {
                video.seekBy(window.seekSeconds)
            } else if (zoomKeys && (event.key === Qt.Key_Equal || event.key === Qt.Key_Plus)) {
                image.zoomIn()
            } else if (zoomKeys && event.key === Qt.Key_Minus) {
                image.zoomOut()
            } else {
                return
            }
            event.accepted = true
        }
    }
}
