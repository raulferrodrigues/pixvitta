import QtQuick
import QtQuick.Templates as T
import Pixvitta

// With a check mark on the right while it is `checked`.
T.MenuItem {
    id: item

    implicitWidth: label.implicitWidth + leftPadding + rightPadding
    implicitHeight: 30
    leftPadding: 9
    rightPadding: 29
    hoverEnabled: true

    background: Rectangle {
        radius: 6
        color: item.highlighted ? Theme.highlight : "transparent"
    }
    contentItem: Text {
        id: label
        text: item.text
        textFormat: Text.PlainText
        color: item.highlighted ? Theme.text : "#e0f3f6f7"
        opacity: item.enabled ? 1 : 0.45
        font.pixelSize: 12
        verticalAlignment: Text.AlignVCenter
    }

    Icon {
        anchors {
            right: parent.right
            rightMargin: 8
            verticalCenter: parent.verticalCenter
        }
        visible: item.checked
        glyph: Icons.check
        size: 15
        lineWidth: 2.4
    }
}
