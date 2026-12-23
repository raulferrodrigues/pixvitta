import QtQuick
import Pixvitta

// Turns the wheel and the keyboard into scrolling. It doesn't scroll anything
// itself: bind `position` and its limits to what does, and move that on
// `moved`. Lay it under the content, so what is over it sees the wheel first.
MouseArea {
    id: area

    required property real position
    property real minimum: 0
    required property real maximum
    // A plain wheel scrolls sideways.
    property bool horizontal: false
    signal moved(real position)
    // The wheel or a touchpad with Ctrl held, which doesn't scroll.
    signal zoomed(real distance, bool touchpad)

    property real animated: 0

    // Scrolls by a distance, smoothly if asked to. Distances that arrive
    // while it is still moving add up.
    function scrollBy(distance, smooth) {
        scrollTo((animation.running ? animation.to : position) + distance, smooth)
    }

    function scrollTo(to, smooth) {
        const target = Math.max(minimum, Math.min(maximum, to))
        animation.stop()
        if (smooth && !Ui.desktop.lessMotion && target !== position) {
            animation.from = position
            animation.to = target
            animation.start()
        } else {
            moved(target)
        }
    }

    // The content moved by `distance`, and `position` with it.
    function shift(distance) {
        if (animation.running && distance !== 0)
            scrollTo(animation.to + distance, true)
    }

    function stop() {
        animation.stop()
    }

    acceptedButtons: Qt.NoButton
    onAnimatedChanged: {
        if (animation.running)
            moved(animated)
    }
    onWheel: (wheel) => {
        const touchpad = wheel.phase !== Qt.NoScrollPhase || wheel.pixelDelta.x !== 0 || wheel.pixelDelta.y !== 0
        const delta = touchpad ? wheel.pixelDelta : wheel.angleDelta
        if (wheel.modifiers & Qt.ControlModifier) {
            zoomed(delta.y, touchpad)
            return
        }
        const distance = horizontal && Math.abs(delta.x) > Math.abs(delta.y) ? delta.x : delta.y
        scrollBy(-distance, !touchpad)
    }

    NumberAnimation {
        id: animation
        target: area
        property: "animated"
        duration: 140
        easing.type: Easing.OutCubic
    }
}
