import QtQuick
import Pixvitta

// One of Icons.
Item {
    id: icon

    property string glyph
    property color color: Theme.text
    property bool filled: false
    property real lineWidth: 2
    property real size: 17

    width: size
    height: size
    onGlyphChanged: canvas.requestPaint()
    onColorChanged: canvas.requestPaint()
    onFilledChanged: canvas.requestPaint()

    // Drawn at the size it has on the screen, to be sharp.
    Canvas {
        id: canvas
        width: icon.width * Ui.scale
        height: icon.height * Ui.scale
        scale: 1 / Ui.scale
        transformOrigin: Item.TopLeft
        onPaint: {
            const context = getContext("2d")
            context.reset()
            context.scale(width / 24, height / 24)
            context.lineWidth = icon.lineWidth
            context.lineCap = "round"
            context.lineJoin = "round"
            context.strokeStyle = icon.color
            context.fillStyle = icon.color
            context.path = icon.glyph
            if (icon.filled)
                context.fill()
            context.stroke()
        }
    }
}
