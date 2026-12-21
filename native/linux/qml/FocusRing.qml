import QtQuick
import Pixvitta

// Drawn around a control that has the keyboard focus.
Rectangle {
    property real gap: 2

    anchors.fill: parent
    anchors.margins: -gap - border.width
    radius: 8 + gap
    color: "transparent"
    border.width: 2
    border.color: Theme.accent
}
