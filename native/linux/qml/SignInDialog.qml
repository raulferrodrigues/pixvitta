import QtQuick
import Pixvitta

// Signs in to ExHentai with two cookies the user copies from their browser.
// What needed the account opens afterwards.
Dialog {
    id: dialog

    property bool refused: false

    title: qsTr("Sign in to ExHentai")
    onAboutToShow: {
        refused = false
        member.clear()
        hash.clear()
        member.forceActiveFocus()
    }

    function submit() {
        refused = !Viewer.signIn(member.text, hash.text)
        if (!refused)
            close()
    }

    Paragraph {
        text: qsTr("Sign in to the E-Hentai forums in your browser, and copy the values of these two cookies of e-hentai.org. The browser’s developer tools list them under Storage or Application.")
    }
    PrimaryButton {
        implicitHeight: 34
        horizontalPadding: 12
        font.pixelSize: 14
        glyph: Icons.externalLink
        iconSize: 16
        text: qsTr("Open the forums")
        onClicked: Viewer.openForums()
    }
    Column {
        width: parent.width
        spacing: 10

        TextField {
            id: member
            width: parent.width
            placeholderText: "ipb_member_id"
            Accessible.name: placeholderText
            inputMethodHints: Qt.ImhDigitsOnly
            onAccepted: hash.forceActiveFocus()
        }
        TextField {
            id: hash
            width: parent.width
            placeholderText: "ipb_pass_hash"
            Accessible.name: placeholderText
            echoMode: TextInput.Password
            inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
            onAccepted: dialog.submit()
        }
        Paragraph {
            visible: dialog.refused
            text: qsTr("These can’t be the values of the two cookies.")
            color: Theme.alert
        }
    }
    Item {
        width: parent.width
        height: 44

        Paragraph {
            anchors {
                left: parent.left
                right: submit.left
                rightMargin: 16
                verticalCenter: parent.verticalCenter
            }
            text: qsTr("They are kept on this computer and sent only to ExHentai.")
            color: Theme.recentPath
            font.pixelSize: 12
        }
        PrimaryButton {
            id: submit
            anchors.right: parent.right
            text: qsTr("Sign in")
            onClicked: dialog.submit()
        }
    }

    component Paragraph: Text {
        width: parent.width
        color: Theme.muted
        font.pixelSize: 14
        lineHeight: 1.2
        wrapMode: Text.Wrap
    }
}
