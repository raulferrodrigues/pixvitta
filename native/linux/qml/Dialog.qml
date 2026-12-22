import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A small dialog: its title, and its content in a column below.
T.Popup {
    id: dialog

    property string title
    // Escape, the close button and a click outside close it.
    property bool closable: true
    property int maximumWidth: 600
    default property alias items: column.data
    readonly property FocusMemory memory: FocusMemory { target: dialog }

    parent: T.Overlay.overlay
    // Not anchored, as that doesn't follow the scale.
    x: Math.round((parent.width - width * scale) / 2)
    y: Math.round((parent.height - height * scale) / 2)
    scale: Ui.scale
    transformOrigin: T.Popup.TopLeft
    width: Math.min(maximumWidth, parent.width / scale - 32)
    implicitHeight: column.height + 2 * padding
    padding: 20
    modal: true
    focus: true
    closePolicy: closable ? T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside : T.Popup.NoAutoClose

    T.Overlay.modal: Rectangle {
        color: "#b3000000"
        Behavior on opacity { NumberAnimation { duration: 120 } }
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 120 }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 90 }
    }
    background: Rectangle {
        radius: 12
        color: Theme.background
        border.color: Theme.border
    }

    contentItem: FocusScope {
        focus: true

        Column {
            id: column
            width: parent.width
            spacing: 20

            Item {
                width: parent.width
                height: 32

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: dialog.title
                    color: Theme.heading
                    font.pixelSize: 18
                    font.weight: Font.DemiBold
                }
                IconButton {
                    anchors {
                        right: parent.right
                        verticalCenter: parent.verticalCenter
                    }
                    visible: dialog.closable
                    width: 32
                    height: 32
                    glyph: Icons.close
                    text: qsTr("Close")
                    onClicked: dialog.close()
                }
            }
        }
    }
}
