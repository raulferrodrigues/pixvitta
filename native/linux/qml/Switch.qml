import QtQuick
import QtQuick.Templates as T
import Pixvitta

T.Switch {
    id: control

    implicitWidth: 36
    implicitHeight: 20
    focusPolicy: Qt.TabFocus
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    HoverHandler { cursorShape: Qt.PointingHandCursor }

    indicator: Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: control.checked ? Theme.accent : Theme.controlBorder

        Behavior on color { ColorAnimation { duration: Ui.duration(150) } }

        Rectangle {
            x: control.checked ? 18 : 2
            y: 2
            width: 16
            height: 16
            radius: 8
            color: control.checked ? Theme.background : Theme.text

            Behavior on x { NumberAnimation { duration: Ui.duration(150); easing.type: Easing.OutCubic } }
        }

        FocusRing { visible: control.visualFocus; radius: height / 2 }
    }
}
