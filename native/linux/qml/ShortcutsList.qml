import QtQuick
import Pixvitta

// Every keyboard shortcut, in two columns where they fit. Each combination is one way to do
// the action; a row lists the alternatives.
Grid {
    id: list

    readonly property var sections: [
        {
            title: qsTr("Navigation"),
            rows: [
                { label: qsTr("Previous file"), combos: [["←"]] },
                { label: qsTr("Next file"), combos: [["→"]] }
            ]
        }, {
            title: qsTr("Viewing"),
            rows: [
                { label: qsTr("Zoom in"), combos: [["Ctrl", "="]] },
                { label: qsTr("Zoom out"), combos: [["Ctrl", "-"]] },
                { label: qsTr("Zoom at pointer"), combos: [[qsTr("Pinch")], ["Ctrl", qsTr("Scroll")]] },
                { label: qsTr("Pan zoomed image"), combos: [[qsTr("Drag")], [qsTr("Scroll")]] },
                { label: qsTr("Toggle fullscreen"), combos: [["F"], ["F11"]] },
                { label: qsTr("Exit fullscreen"), combos: [["Esc"]] }
            ]
        }, {
            title: qsTr("Video"),
            rows: [
                { label: qsTr("Play or pause"), combos: [[qsTr("Space")], ["K"]] },
                { label: qsTr("Back 5 seconds"), combos: [["J"]] },
                { label: qsTr("Forward 5 seconds"), combos: [["L"]] }
            ]
        }, {
            title: qsTr("Continuous view"),
            rows: [
                { label: qsTr("Scroll"), combos: [["↑"], ["↓"]] },
                { label: qsTr("Scroll a page"), combos: [["PgUp"], ["PgDn"], [qsTr("Space")]] },
                { label: qsTr("Scroll back a page"), combos: [["Shift", qsTr("Space")]] },
                { label: qsTr("Jump to start or end"), combos: [["Home"], ["End"]] },
                { label: qsTr("Column width"), combos: [["Ctrl", "="], ["Ctrl", "-"], ["Ctrl", qsTr("Scroll")]] }
            ]
        }, {
            title: qsTr("App"),
            rows: [
                { label: qsTr("Open folder"), combos: [["Ctrl", "O"]] },
                { label: qsTr("Add folder"), combos: [["Ctrl", "Shift", "O"]] },
                { label: qsTr("Show or hide sources"), combos: [["Ctrl", "B"]] },
                { label: qsTr("Refresh source"), combos: [["Ctrl", "R"]] },
                { label: qsTr("Download current media"), combos: [[qsTr("Numpad 0")]] },
                { label: qsTr("Menu for the file"), combos: [["Menu"], ["Shift", "F10"]] },
                { label: qsTr("Settings"), combos: [["Ctrl", ","]] },
                { label: qsTr("Interface size"), combos: [["Ctrl", "Shift", "="], ["Ctrl", "Shift", "-"]] },
                { label: qsTr("Normal interface size"), combos: [["Ctrl", "Shift", "0"]] },
                { label: qsTr("Show keyboard shortcuts"), combos: [["?"]] },
                { label: qsTr("Close window"), combos: [["Ctrl", "W"]] }
            ]
        }
    ]

    columns: width < 560 ? 1 : 2
    columnSpacing: 32
    rowSpacing: 20

    Repeater {
        model: [list.sections.slice(0, 3), list.sections.slice(3)]
        delegate: Column {
            required property var modelData

            width: (list.width - (list.columns - 1) * list.columnSpacing) / list.columns
            spacing: 20

            Repeater {
                model: parent.modelData
                delegate: Column {
                    id: section

                    required property var modelData

                    width: parent.width
                    spacing: 6

                    Text {
                        bottomPadding: 2
                        text: section.modelData.title
                        color: Theme.section
                        font.pixelSize: 12
                        font.weight: Font.DemiBold
                        font.capitalization: Font.AllUppercase
                        font.letterSpacing: 0.4
                    }
                    Repeater {
                        model: section.modelData.rows
                        delegate: ShortcutRow {
                            width: section.width
                        }
                    }
                }
            }
        }
    }

    component ShortcutRow: Item {
        id: row

        required property var modelData

        height: 24

        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: row.modelData.label
            color: Theme.text
            font.pixelSize: 14
        }
        Row {
            anchors.right: parent.right
            spacing: 6

            Repeater {
                model: row.modelData.combos
                delegate: Row {
                    id: combo

                    required property var modelData
                    required property int index

                    spacing: 4

                    Text {
                        visible: combo.index > 0
                        rightPadding: 2
                        height: 24
                        verticalAlignment: Text.AlignVCenter
                        text: "/"
                        color: Theme.muted
                        font.pixelSize: 12
                    }
                    Repeater {
                        model: combo.modelData
                        delegate: Rectangle {
                            required property string modelData

                            width: Math.max(24, cap.implicitWidth + 12)
                            height: 24
                            radius: 6
                            color: Theme.control
                            border.color: Theme.controlBorder

                            Text {
                                id: cap
                                anchors.centerIn: parent
                                text: parent.modelData
                                color: Theme.text
                                font.pixelSize: 12
                            }
                        }
                    }
                }
            }
        }
    }
}
