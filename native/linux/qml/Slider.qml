import QtQuick
import Pixvitta

// A horizontal track, from 0 to 1, that follows the pointer while it is
// held. It shows the dragged position at once, before `value` catches up. With
// the keyboard focus, Up and Down move it; Left and Right stay with the viewer.
Item {
    id: slider

    property real value: 0
    property color color
    // How far a key moves it.
    property real step: 0
    // What it is, and its value in words, for screen readers.
    property string name
    property string valueText
    readonly property real minimumValue: 0
    readonly property real maximumValue: 1
    readonly property real stepSize: step
    // Held by the pointer. Set it to false to end a drag early.
    property bool pressed: false
    // Before 6.10.3, Qt reports hovering on a disabled item too.
    readonly property bool hovered: enabled && sliderHover.hovered
    // Where the pointer is along the track, while pressed or hovered.
    readonly property real pointer: pressed ? dragged : fractionAt(sliderHover.point.position.x)
    property real dragged: 0
    readonly property real shown: Math.max(0, Math.min(1, pressed ? dragged : value))
    signal moved(real fraction)

    function fractionAt(x) {
        return width > 0 ? Math.max(0, Math.min(1, x / width)) : 0
    }

    function drag(x) {
        dragged = fractionAt(x)
        moved(dragged)
    }

    activeFocusOnTab: enabled
    Accessible.role: Accessible.Slider
    Accessible.name: name
    Accessible.description: valueText
    Keys.onUpPressed: moved(Math.min(1, value + step))
    Keys.onDownPressed: moved(Math.max(0, value - step))

    HoverHandler { id: sliderHover }

    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onPressed: (mouse) => {
            slider.pressed = true
            slider.drag(mouse.x)
        }
        onPositionChanged: (mouse) => {
            if (slider.pressed)
                slider.drag(mouse.x)
        }
        onReleased: slider.pressed = false
        onCanceled: slider.pressed = false
    }

    Rectangle {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        height: slider.pressed || slider.hovered ? 6 : 4
        radius: height / 2
        color: "#3dffffff"

        FocusRing {
            visible: slider.activeFocus
            radius: parent.radius + gap
        }
        Rectangle {
            width: parent.width * slider.shown
            height: parent.height
            radius: parent.radius
            color: slider.color
        }
    }

    Rectangle {
        x: parent.width * slider.shown - width / 2
        anchors.verticalCenter: parent.verticalCenter
        width: 12
        height: 12
        radius: 6
        color: slider.color
    }
}
