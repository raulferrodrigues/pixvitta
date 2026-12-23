import QtQuick

// What asks for a context menu, over all of its parent: a click of the right
// button, or a finger held still.
Item {
    id: gesture

    // `position` is in the parent. `spot` is where the menu opens for a
    // finger, and null for it to open at the pointer.
    signal wanted(point position, Item spot)

    anchors.fill: parent

    Item { id: spot }
    TapHandler {
        // The buttons alone would let a finger's tap through.
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
        acceptedButtons: Qt.RightButton
        onTapped: (point) => gesture.wanted(point.position, null)
    }
    TapHandler {
        acceptedDevices: PointerDevice.TouchScreen
        onLongPressed: {
            Ui.pointer.taps = false
            spot.x = point.position.x
            spot.y = point.position.y
            gesture.wanted(point.position, spot)
        }
    }
}
