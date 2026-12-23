import QtQuick
import Pixvitta

// Signs in to ExHentai with the account of a browser, or with two cookies the
// user copies from one. What needed the account opens afterwards.
Dialog {
    id: dialog

    // Why it didn't work.
    property string problem

    title: qsTr("Sign in to ExHentai")
    onAboutToShow: {
        problem = ""
        member.clear()
        hash.clear()
        Viewer.findBrowsers()
        if (Viewer.browsers.length === 0)
            member.forceActiveFocus()
    }

    onAboutToHide: Viewer.cancelSignIn()

    function submit() {
        if (Viewer.signIn(member.text, hash.text))
            close()
        else
            problem = qsTr("These can’t be the values of the two cookies.")
    }

    Connections {
        target: Viewer
        function onSignInFinished(problem) {
            dialog.problem = problem
            if (problem === "")
                dialog.close()
        }
    }

    Column {
        width: parent.width
        spacing: 12

        Paragraph {
            text: Viewer.browsers.length > 0
                  ? qsTr("Sign in to the E-Hentai forums in your browser, then choose that browser. Pixvitta reads the forums’ two cookies from it, and nothing else.")
                  : qsTr("Sign in to the E-Hentai forums in your browser, then copy two cookies from it.")
        }
        Flow {
            width: parent.width
            spacing: 8

            DialogButton {
                glyph: Icons.externalLink
                text: qsTr("Open the forums")
                onClicked: Viewer.openForums()
            }
            Repeater {
                model: Viewer.browsers

                DialogButton {
                    required property string modelData
                    required property int index

                    // Not disabled, which would lose the focus.
                    opacity: Viewer.signingIn ? 0.6 : 1
                    text: qsTr("Use %1").arg(modelData)
                    onClicked: {
                        dialog.problem = ""
                        Viewer.signInFrom(index)
                    }
                }
            }
        }
    }
    Paragraph {
        visible: dialog.problem !== ""
        text: dialog.problem
        color: Theme.alert
    }
    Column {
        width: parent.width
        spacing: 10

        Paragraph {
            text: qsTr("Or paste the values of these cookies of e-hentai.org. The browser’s developer tools list them under Storage or Application.")
        }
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

    component DialogButton: PrimaryButton {
        implicitHeight: 34
        horizontalPadding: 12
        font.pixelSize: 14
        iconSize: 16
    }
}
