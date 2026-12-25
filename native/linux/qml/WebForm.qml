import QtQuick
import Pixvitta

// Opens an address that is pasted or typed.
Column {
    id: form

    function start() {
        field.clear()
        focusField()
    }

    // Keeps what is typed.
    function focusField() { field.forceActiveFocus() }

    spacing: 10

    Item {
        width: parent.width
        height: 44

        TextField {
            id: field
            anchors {
                left: parent.left
                right: submit.left
                rightMargin: 10
            }
            glyph: Icons.link
            placeholderText: qsTr("Paste a supported URL")
            Accessible.name: qsTr("Address")
            inputMethodHints: Qt.ImhUrlCharactersOnly
            onAccepted: Viewer.openAddress(text)
        }
        PrimaryButton {
            id: submit
            anchors.right: parent.right
            enabled: !Viewer.loading
            opacity: enabled ? 1 : 0.6
            glyph: Icons.web
            iconSize: 18
            text: qsTr("Open source")
            onClicked: Viewer.openAddress(field.text)
        }
    }
    Text {
        width: parent.width
        text: qsTr("Supports 4chan thread, E-Hentai, ExHentai, and nhentai gallery URLs.")
        color: Theme.recentPath
        font.pixelSize: 12
        wrapMode: Text.Wrap
    }
}
