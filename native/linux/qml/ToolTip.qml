import QtQuick
import QtQuick.Templates as T
import Pixvitta

T.ToolTip {
    id: tip

    scale: Ui.scale
    transformOrigin: T.Popup.TopLeft
    x: parent ? (parent.width - width) / 2 : 0
    y: parent ? parent.height + 7 : 0
    implicitWidth: Math.min(260, contentItem.implicitWidth + leftPadding + rightPadding)
    implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
    margins: 8
    horizontalPadding: 8
    verticalPadding: 6
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutsideParent | T.Popup.CloseOnReleaseOutsideParent

    contentItem: Text {
        text: tip.text
        textFormat: Text.PlainText
        color: Theme.text
        font.pixelSize: 12
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
    }
    background: Rectangle {
        color: Theme.popup
        radius: 6
        border.color: Theme.border
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Ui.duration(100) }
    }
}
