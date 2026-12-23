import QtQuick
import Pixvitta

// Asks before a mix is replaced by what the user opens. Enter replaces it, and
// Escape keeps it.
Dialog {
    id: dialog

    property string mix
    property int count: 0
    property bool saved: false

    title: qsTr("Replace the mix?")
    width: Math.min(420, parent.width - 32)
    onOpened: replace.forceActiveFocus(Qt.TabFocusReason)

    Text {
        width: parent.width
        text: qsTr("This closes %1, a mix of %2 sources.").arg(dialog.mix).arg(dialog.count) + " "
            + (dialog.saved ? qsTr("It stays in your recent sources, so you can open it again.")
                            : qsTr("It is not saved, so it cannot be opened again."))
        textFormat: Text.PlainText
        color: Theme.muted
        font.pixelSize: 14
        lineHeight: 1.25
        wrapMode: Text.Wrap
    }
    Row {
        anchors.right: parent.right
        spacing: 8

        PrimaryButton {
            implicitHeight: 36
            font.pixelSize: 14
            fill: "transparent"
            outline: "transparent"
            color: Theme.muted
            text: qsTr("Keep the mix")
            onClicked: dialog.close()
        }
        PrimaryButton {
            id: replace
            implicitHeight: 36
            font.pixelSize: 14
            text: qsTr("Replace")
            onClicked: {
                dialog.close()
                Viewer.replace()
            }
        }
    }

    Connections {
        target: Viewer
        function onReplaceWanted(title, count, saved) {
            dialog.mix = title
            dialog.count = count
            dialog.saved = saved
            dialog.open()
        }
    }
}
