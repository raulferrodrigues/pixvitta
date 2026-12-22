import QtQuick
import Pixvitta

// Zooms and pans an ImageItem: Ctrl and the wheel zoom at the pointer, and a
// pinch does too. Once zoomed in, the wheel and dragging pan, as in the
// Electron app.
MouseArea {
    id: area

    required property ImageItem image
    property point start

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
                area.image.zoomBy(activeScale / lastScale, centroid.position.x, centroid.position.y)
            lastScale = activeScale
        }
    }
}
