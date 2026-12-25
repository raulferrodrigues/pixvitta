import QtQuick
import Pixvitta

// Turns the wheel, a touchscreen and the keyboard into scrolling. It doesn't
// scroll anything itself: bind `position` and its limits to what does, and
// move that on `moved`. Lay it under the content, so what is over it sees the
// wheel first; a finger scrolls from anywhere in their parent.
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
    // How far the content has moved by itself since the animation started.
    property real shifted: 0

    // Scrolls by a distance, smoothly if asked to. Distances that arrive
    // while it is still moving add up.
    function scrollBy(distance, smooth) {
        scrollTo((animation.running ? limited(animation.to + shifted) : position) + distance, smooth)
    }

    function scrollTo(to, smooth) {
        const target = limited(to)
        stop()
        if (smooth && !Ui.desktop.lessMotion && target !== position) {
            shifted = 0
            animation.from = position
            animation.to = target
            animation.start()
        } else {
            moved(target)
        }
    }

    // The content moved by `distance`, and `position` with it. A smooth scroll
    // goes on from there.
    function shift(distance) {
        shifted += distance
    }

    function stop() {
        animation.stop()
        glide.speed = 0
    }

    function limited(to) {
        return Math.max(minimum, Math.min(maximum, to))
    }

    acceptedButtons: Qt.NoButton
    onAnimatedChanged: {
        if (animation.running)
            moved(animated + shifted)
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

    DragHandler {
        id: finger

        readonly property real along: area.horizontal ? centroid.position.x : centroid.position.y
        property real last: 0
        property real lastTime: 0

        parent: area.parent
        target: null
        acceptedDevices: PointerDevice.TouchScreen
        xAxis.enabled: area.horizontal
        yAxis.enabled: !area.horizontal
        onActiveChanged: {
            if (active) {
                last = along
                Ui.pointer.taps = true
            }
        }
        onAlongChanged: {
            if (!active)
                return
            area.moved(area.limited(area.position + last - along))
            last = along
            lastTime = Date.now()
        }
    }
    // Touching what glides holds it, and clicks nothing.
    Connections {
        target: Ui.pointer
        function onTouched(position) {
            if (!glide.running || !area.parent.contains(area.parent.mapFromItem(null, position)))
                return
            glide.speed = 0
            Ui.pointer.taps = false
        }
        // Lifted while moving, it goes on for a while. The handler also ends
        // when a second finger comes, which doesn't let go.
        function onLifted() {
            if (finger.active && Date.now() - finger.lastTime < 50)
                glide.speed = -(area.horizontal ? finger.centroid.velocity.x : finger.centroid.velocity.y) / Ui.scale
        }
    }
    FrameAnimation {
        id: glide

        // In pixels a second.
        property real speed: 0

        running: Math.abs(speed) > 10
        onTriggered: {
            const to = area.limited(area.position + speed * frameTime)
            // It fades like the scrolling of a browser.
            speed = to === area.position ? 0 : speed * Math.exp(-frameTime / 0.325)
            area.moved(to)
        }
    }
    NumberAnimation {
        id: animation
        target: area
        property: "animated"
        duration: 140
        easing.type: Easing.OutCubic
    }
}
