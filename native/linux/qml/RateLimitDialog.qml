import QtQuick
import Pixvitta

// Shows itself once a site has refused a request for coming too soon, and
// leaves nothing to do but quit.
Dialog {
    id: dialog

    title: qsTr("Request limit reached")
    closable: false
    width: Math.min(440, parent.width - 32)
    visible: Viewer.rateLimited
    onOpened: quit.forceActiveFocus()

    Text {
        width: parent.width
        text: qsTr("Pixvitta was rate-limited by a media provider and must quit to stop further requests.")
        color: Theme.state
        font.pixelSize: 14
        wrapMode: Text.Wrap
    }
    PrimaryButton {
        id: quit
        anchors.right: parent.right
        text: qsTr("Quit Pixvitta")
        onClicked: Qt.quit()
    }
}
