import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A button with an icon, named by `text` in its tooltip.
T.AbstractButton {
    id: button

    property string glyph
    property real iconSize: 17
    property bool filled: false
    property real radius: 6
    property color color: Theme.muted
    // Behind the icon and around the button, when it isn't hovered or on.
    property color fill: "transparent"
    property color outline: "transparent"
    // It opens something of its own, so the tooltip stays away.
    property bool popupOpen: false
    readonly property bool lit: enabled && (hovered || checked || popupOpen)

    implicitWidth: 30
    implicitHeight: 30
    opacity: enabled ? 1 : 0.45
    focusPolicy: Qt.TabFocus
    hoverEnabled: true
    Accessible.name: text
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    HoverHandler { cursorShape: Qt.PointingHandCursor }

    background: Rectangle {
        radius: button.radius
        color: button.lit ? (button.fill.a > 0 ? Theme.panelHover : Theme.controlMuted) : button.fill
        border.color: button.outline

        FocusRing { visible: button.visualFocus; radius: button.radius + gap }
    }
    contentItem: Item {
        Icon {
            anchors.centerIn: parent
            glyph: button.glyph
            size: button.iconSize
            filled: button.filled
            color: button.lit ? Theme.text : button.color
        }
    }

    Loader {
        anchors.fill: parent
        active: (button.hovered || button.visualFocus) && !button.popupOpen && !button.pressed && button.text !== ""
        sourceComponent: ToolTip {
            text: button.text
            delay: 600
            visible: true
        }
    }
}
