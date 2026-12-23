import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A small dialog: its title, and its content in a column below. It scrolls
// where the window is too low for it.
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
    height: Math.min(implicitHeight, parent.height / scale - 32)
    implicitHeight: body.contentHeight
    modal: true
    focus: true
    closePolicy: closable ? T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside : T.Popup.NoAutoClose

    T.Overlay.modal: Rectangle {
        color: "#b3000000"
        Behavior on opacity { NumberAnimation { duration: Ui.duration(120) } }
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Ui.duration(120) }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Ui.duration(90) }
    }
    background: Rectangle {
        radius: 12
        color: Theme.background
        border.color: Theme.border
    }

    contentItem: FocusScope {
        readonly property Item focused: Window.activeFocusItem

        focus: true
        // Brings a control reached with the keyboard into view.
        onFocusedChanged: {
            let item = focused
            while (item && item !== column)
                item = item.parent
            if (!item)
                return
            const top = focused.mapToItem(body.contentItem, 0, 0).y
            body.contentY = Math.max(Math.min(body.contentY, top - column.x),
                                     top + focused.height + column.x - body.height)
        }

        Flickable {
            id: body
            anchors.fill: parent
            contentHeight: column.height + 2 * column.y
            boundsBehavior: Flickable.StopAtBounds
            clip: true

            Column {
                id: column
                x: 20
                y: 20
                width: body.width - 2 * x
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
}
