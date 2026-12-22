import QtQuick
import Pixvitta

// One of Icons.
Canvas {
    id: icon

    property string glyph
    property color color: Theme.text
    property bool filled: false
    property real lineWidth: 2
    property real size: 17

    width: size
    height: size
    onGlyphChanged: requestPaint()
    onColorChanged: requestPaint()
    onPaint: {
        const context = getContext("2d")
        context.reset()
        context.scale(width / 24, height / 24)
        context.lineWidth = lineWidth
        context.lineCap = "round"
        context.lineJoin = "round"
        context.strokeStyle = color
        context.fillStyle = color
        context.path = glyph
        if (filled)
            context.fill()
        context.stroke()
    }
}
