pragma Singleton
import QtQuick
import Pixvitta

// What the settings with several values can be, for menus and Select.
QtObject {
    readonly property var fileOrders: [
        { value: Settings.OrderName, text: qsTr("Name") },
        { value: Settings.OrderKind, text: qsTr("Kind") },
        { value: Settings.OrderLastOpened, text: qsTr("Date Last Opened") },
        { value: Settings.OrderDateAdded, text: qsTr("Date Added") },
        { value: Settings.OrderDateModified, text: qsTr("Date Modified") },
        { value: Settings.OrderDateCreated, text: qsTr("Date Created") },
        { value: Settings.OrderSize, text: qsTr("Size") },
        { value: Settings.OrderRandom, text: qsTr("Random") }
    ]
    readonly property var layouts: [
        { value: Settings.Classic, text: qsTr("Classic") },
        { value: Settings.Immersive, text: qsTr("Immersive") }
    ]
    readonly property var mediaSizes: [
        { value: Settings.NativeOrSmaller, text: qsTr("Native or smaller") },
        { value: Settings.FitWindow, text: qsTr("Fit window") }
    ]
}
