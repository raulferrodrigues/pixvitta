import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A button with a label, and an icon before it if `glyph` is set.
T.AbstractButton {
    id: button

    property string glyph
    property real iconSize: 20
    property color fill: Theme.panel
    property color outline: Theme.controlBorder
    property color color: Theme.text

    implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
    implicitHeight: 44
    horizontalPadding: 16
    font.pixelSize: 16
    font.weight: Font.Medium
    focusPolicy: Qt.TabFocus
    hoverEnabled: true
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    HoverHandler { cursorShape: Qt.PointingHandCursor }

    background: Rectangle {
        radius: 8
        color: button.hovered ? Theme.panelHover : button.fill
        border.color: button.outline

        FocusRing { visible: button.visualFocus }
    }
    contentItem: Item {
        implicitWidth: row.implicitWidth

        Row {
            id: row
            anchors.centerIn: parent
            spacing: 8

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: button.glyph !== ""
                glyph: button.glyph
                size: button.iconSize
                color: label.color
            }
            Text {
                id: label
                anchors.verticalCenter: parent.verticalCenter
                text: button.text
                font: button.font
                color: button.hovered ? Theme.text : button.color
            }
        }
    }
}
