import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A heading in a Menu.
T.MenuItem {
    id: item

    implicitHeight: 26
    implicitWidth: label.implicitWidth + leftPadding + rightPadding
    horizontalPadding: 9
    enabled: false
    contentItem: Text {
        id: label
        text: item.text
        color: "#b8b8c2c7"
        font.pixelSize: 11
        font.weight: Font.DemiBold
        verticalAlignment: Text.AlignVCenter
    }
}
