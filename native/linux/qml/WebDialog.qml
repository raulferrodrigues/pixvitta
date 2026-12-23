import QtQuick
import Pixvitta

// Opens an address while a collection is open. It stays until that worked.
Dialog {
    id: dialog

    title: qsTr("Open from the web")
    onAboutToShow: {
        Viewer.dismissError()
        form.start()
    }

    WebForm {
        id: form
        width: parent.width
    }
    Item {
        width: parent.width
        height: Math.max(message.height, signIn.visible ? signIn.height : 0)
        visible: Viewer.error !== ""

        Text {
            id: message
            anchors {
                left: parent.left
                right: signIn.visible ? signIn.left : parent.right
                rightMargin: signIn.visible ? 12 : 0
                verticalCenter: parent.verticalCenter
            }
            text: Viewer.error
            textFormat: Text.PlainText
            color: Theme.alert
            font.pixelSize: 14
            wrapMode: Text.Wrap
        }
        PrimaryButton {
            id: signIn
            anchors.right: parent.right
            visible: Viewer.signInNeeded
            implicitHeight: 34
            font.pixelSize: 14
            text: qsTr("Sign in")
            onClicked: Ui.signInWanted()
        }
    }

    Connections {
        target: Viewer
        function onCollectionChanged() { dialog.close() }
    }
}
