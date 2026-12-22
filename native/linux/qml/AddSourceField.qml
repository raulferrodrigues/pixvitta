import QtQuick
import Pixvitta

// Adds a source by its address or path, or a folder that is picked. What went
// wrong with that shows below.
Column {
    id: form

    // What was entered, until it is added.
    property string pending

    function start() { field.forceActiveFocus() }

    function submit() {
        if (Viewer.loading || field.text.trim() === "")
            return
        pending = field.text
        Viewer.addLocation(pending)
    }

    spacing: 8

    Connections {
        target: Viewer
        // An add from elsewhere leaves what is typed alone.
        function onAddFinished(there) {
            if (there && field.text === form.pending)
                field.clear()
            form.pending = ""
        }
    }

    TextField {
        id: field
        width: parent.width
        implicitHeight: 34
        leftPadding: 32
        rightPadding: buttons.width + 6
        glyph: Icons.link
        glyphSize: 14
        font.pixelSize: 12
        placeholderText: qsTr("Paste a URL or path")
        Accessible.name: qsTr("Add a source")
        Accessible.description: qsTr("Supports folder paths, and 4chan thread, E-Hentai, ExHentai, and nhentai gallery URLs.")
        inputMethodHints: Qt.ImhUrlCharactersOnly
        // It keeps the focus, so an address that fails can be corrected.
        readOnly: Viewer.loading
        onTextEdited: Viewer.dismissNotice()
        onAccepted: form.submit()

        Row {
            id: buttons
            anchors {
                right: parent.right
                rightMargin: 3
                verticalCenter: parent.verticalCenter
            }

            FieldButton {
                visible: field.text.trim() !== ""
                glyph: Icons.enter
                iconSize: 14
                color: Theme.accent
                text: qsTr("Add (Enter)")
                onClicked: form.submit()
            }
            Item {
                width: 7
                height: 26

                Rectangle {
                    anchors.centerIn: parent
                    width: 1
                    height: 16
                    color: Theme.border
                }
            }
            FieldButton {
                glyph: Icons.folderPlus
                iconSize: 15
                text: qsTr("Add a folder…")
                onClicked: Ui.anotherFolderWanted()
            }
        }
    }
    Note {
        visible: Viewer.error !== ""
        glyph: Icons.alert
        color: Theme.alert
        text: Viewer.error
        signIn: Viewer.signInNeeded
    }
    Note {
        visible: Viewer.notice !== ""
        glyph: Icons.info
        iconColor: Theme.accent
        text: Viewer.notice
    }

    component FieldButton: IconButton {
        width: 26
        height: 26
        radius: 5
        enabled: !Viewer.loading
    }

    component Note: Item {
        property alias glyph: icon.glyph
        property alias text: label.text
        property color color: Theme.muted
        property color iconColor: color
        property bool signIn: false

        width: form.width
        height: Math.max(label.height, button.visible ? button.height : 0)

        Icon {
            id: icon
            y: 1
            size: 13
            color: parent.iconColor
        }
        Text {
            id: label
            x: 19
            textFormat: Text.PlainText
            width: parent.width - x - (button.visible ? button.width + 6 : 0)
            color: parent.color
            font.pixelSize: 11
            lineHeight: 1.2
            wrapMode: Text.Wrap
        }
        PrimaryButton {
            id: button
            anchors.right: parent.right
            visible: parent.signIn
            implicitHeight: 24
            horizontalPadding: 8
            font.pixelSize: 11
            text: qsTr("Sign in")
            onClicked: Ui.signInWanted()
        }
    }
}
