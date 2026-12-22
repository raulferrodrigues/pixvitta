import QtQuick
import Pixvitta

// In place of the current file, when it can't be shown.
Column {
    spacing: 16

    Text {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(implicitWidth, 480)
        text: qsTr("Could not load %1.").arg(Viewer.currentName)
        textFormat: Text.PlainText
        color: Theme.state
        font.pixelSize: 16
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
    }
    PrimaryButton {
        anchors.horizontalCenter: parent.horizontalCenter
        glyph: Icons.next
        text: qsTr("Next")
        onClicked: Viewer.next()
    }
}
