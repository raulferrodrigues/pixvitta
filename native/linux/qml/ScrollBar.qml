import QtQuick
import Pixvitta

// A vertical scrollbar over the same range as a ScrollArea. `view` is the
// height that shows at once.
Item {
    id: bar

    required property real position
    property real minimum: 0
    required property real maximum
    required property real view
    signal moved(real position)

    readonly property real range: maximum - minimum

    width: 10
    visible: range > 0.5

    Rectangle {
        id: thumb
        x: 3
        y: 3 + (parent.height - 6 - height) * (bar.range > 0 ? (bar.position - bar.minimum) / bar.range : 0)
        width: 4
        height: Math.max(28, (parent.height - 6) * bar.view / (bar.range + bar.view))
        radius: 2
        color: mouse.pressed || mouse.containsMouse ? Theme.scrollbarHover : Theme.scrollbar
    }

    MouseArea {
        id: mouse

        // Where the thumb is held.
        property real held

        function follow(y) {
            const room = height - 6 - thumb.height
            if (room > 0)
                bar.moved(bar.minimum + bar.range * Math.max(0, Math.min(1, (y - held - 3) / room)))
        }

        anchors.fill: parent
        hoverEnabled: true
        // Dragging it with a finger isn't dragging the content.
        preventStealing: true
        onPressed: (event) => {
            const onThumb = event.y >= thumb.y && event.y <= thumb.y + thumb.height
            held = onThumb ? event.y - thumb.y : thumb.height / 2
            follow(event.y)
        }
        onPositionChanged: (event) => {
            if (pressed)
                follow(event.y)
        }
    }
}
