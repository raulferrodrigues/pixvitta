import QtQuick
import Pixvitta

// What went wrong last, or something else to say, until it is dismissed or a
// while has passed.
Rectangle {
    id: notice

    property bool wanted: true
    readonly property bool failed: Viewer.error !== ""

    function dismiss() {
        Viewer.dismissError()
        Viewer.dismissNotice()
    }

    visible: wanted && (failed || Viewer.notice !== "")
    width: Math.min(row.implicitWidth, parent.width - 32)
    height: Math.max(44, label.height + 20)
    radius: 10
    color: Theme.popup
    border.color: Theme.controlBorder

    // Keeps clicks from reaching the media.
    MouseArea { anchors.fill: parent }

    Timer {
        id: timer
        interval: notice.failed ? 8000 : 4000
        running: notice.visible
        onTriggered: notice.dismiss()
    }
    // One error can follow another without the notice hiding in between.
    Connections {
        target: Viewer
        function onErrorChanged() {
            if (notice.visible)
                timer.restart()
        }
    }

    Item {
        id: row
        anchors.fill: parent
        implicitWidth: 40 + label.implicitWidth + 12 + (signIn.visible ? signIn.width + 8 : 0) + 44

        Icon {
            x: 14
            anchors.verticalCenter: parent.verticalCenter
            glyph: notice.failed ? Icons.alert : Icons.info
            size: 18
            color: notice.failed ? Theme.alert : Theme.accent
        }
        Text {
            id: label
            anchors {
                left: parent.left
                leftMargin: 40
                right: signIn.visible ? signIn.left : dismiss.left
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            text: notice.failed ? Viewer.error : Viewer.notice
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: 14
            wrapMode: Text.Wrap
        }
        PrimaryButton {
            id: signIn
            anchors {
                right: dismiss.left
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            visible: Viewer.signInNeeded
            implicitHeight: 28
            horizontalPadding: 10
            font.pixelSize: 13
            text: qsTr("Sign in")
            onClicked: Ui.signInWanted()
        }
        IconButton {
            id: dismiss
            anchors {
                right: parent.right
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            focusPolicy: Qt.NoFocus
            glyph: Icons.close
            iconSize: 15
            text: qsTr("Dismiss")
            onClicked: notice.dismiss()
        }
    }
}
