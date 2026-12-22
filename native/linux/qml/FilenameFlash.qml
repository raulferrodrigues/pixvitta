import QtQuick
import Pixvitta

// Shows the current file's name for a moment whenever that file changes, and
// in a mix the source it is from.
Text {
    id: flash

    readonly property string mediaId: Viewer.currentId

    onMediaIdChanged: {
        if (mediaId !== "")
            animation.restart()
    }
    opacity: 0
    text: Viewer.currentName + (Viewer.currentSource !== "" ? " · " + Viewer.currentSource : "")
    textFormat: Text.PlainText
    color: "#e0f5f7f9"
    font.pixelSize: 13
    font.weight: Font.DemiBold
    style: Text.Outline
    styleColor: "#a0000000"
    horizontalAlignment: Text.AlignHCenter
    elide: Text.ElideMiddle

    SequentialAnimation {
        id: animation

        NumberAnimation { target: flash; property: "opacity"; to: 1; duration: Ui.duration(140) }
        PauseAnimation { duration: 720 }
        NumberAnimation { target: flash; property: "opacity"; to: 0; duration: Ui.duration(940) }
    }
}
