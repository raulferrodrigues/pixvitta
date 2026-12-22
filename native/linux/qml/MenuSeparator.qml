import QtQuick
import QtQuick.Templates as T
import Pixvitta

T.MenuSeparator {
    implicitHeight: 9
    height: visible ? implicitHeight : 0
    contentItem: Item {
        Rectangle {
            anchors {
                left: parent.left
                right: parent.right
                margins: 5
                verticalCenter: parent.verticalCenter
            }
            height: 1
            color: Theme.highlight
        }
    }
}
