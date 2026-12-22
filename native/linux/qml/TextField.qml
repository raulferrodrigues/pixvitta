import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A line of text to type in, with an icon before it if `glyph` is set. It
// keeps the keys it uses to itself.
T.TextField {
    id: field

    property string glyph
    property real glyphSize: 16

    implicitHeight: 44
    leftPadding: glyph !== "" ? 36 : 12
    rightPadding: 12
    verticalAlignment: TextInput.AlignVCenter
    color: Theme.recentText
    selectionColor: Theme.accent
    selectedTextColor: Theme.background
    placeholderTextColor: Theme.recentPath
    font.pixelSize: 14
    selectByMouse: true
    activeFocusOnTab: true

    HoverHandler { cursorShape: Qt.IBeamCursor }

    background: Rectangle {
        radius: 8
        color: "#b3101214"
        border.color: field.activeFocus ? Theme.accent : Theme.controlBorder

        Rectangle {
            anchors.fill: parent
            anchors.margins: -border.width
            visible: field.activeFocus && Viewer.settings.glowEffects
            radius: parent.radius + border.width
            color: "transparent"
            border.width: 3
            border.color: Theme.glow
        }
    }

    Icon {
        x: 12
        anchors.verticalCenter: parent.verticalCenter
        visible: field.glyph !== ""
        glyph: field.glyph
        size: field.glyphSize
        color: Theme.recentPath
    }
    Text {
        anchors {
            fill: parent
            leftMargin: field.leftPadding
            rightMargin: field.rightPadding
        }
        visible: field.length === 0 && field.preeditText === ""
        text: field.placeholderText
        color: field.placeholderTextColor
        font: field.font
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
}
