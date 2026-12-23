import QtQuick

// Text whose digits are all as wide as each other, so it stays still while it
// counts. Qt can ask a font for that itself from 6.6.
Row {
    id: digits

    property string text
    property color color
    property alias font: zero.font

    Accessible.role: Accessible.StaticText
    Accessible.name: text

    TextMetrics {
        id: zero
        text: "0"
    }
    Repeater {
        model: digits.text.length
        delegate: Text {
            required property int index
            readonly property string character: digits.text.charAt(index)

            width: character >= "0" && character <= "9" ? Math.ceil(zero.advanceWidth) : implicitWidth
            text: character
            color: digits.color
            font: digits.font
            horizontalAlignment: Text.AlignHCenter
        }
    }
}
