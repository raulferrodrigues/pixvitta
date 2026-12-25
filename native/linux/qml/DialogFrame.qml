import QtQuick
import QtQuick.Templates as T
import Pixvitta

// What every dialog is: centred over a shaded window, fading in and out, and
// giving the keyboard focus back when it closes.
T.Popup {
    id: frame

    property color shade: "#b3000000"
    readonly property FocusMemory memory: FocusMemory { target: frame }

    parent: T.Overlay.overlay
    // Not anchored, as that doesn't follow the scale.
    x: Math.round((parent.width - width * scale) / 2)
    y: Math.round((parent.height - height * scale) / 2)
    scale: Ui.scale
    transformOrigin: T.Popup.TopLeft
    modal: true
    focus: true

    T.Overlay.modal: Rectangle {
        color: frame.shade
        Behavior on opacity { NumberAnimation { duration: Ui.duration(120) } }
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Ui.duration(120) }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Ui.duration(90) }
    }
}
