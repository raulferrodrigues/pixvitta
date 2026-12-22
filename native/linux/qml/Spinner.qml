import QtQuick
import Pixvitta

// Turns while `running`. It waits a moment before it shows, so work that is
// done quickly doesn't make it flash.
Item {
    id: spinner

    required property bool running
    property real size: 34

    width: size
    height: size
    visible: running && !delay.running

    Timer {
        id: delay
        interval: 250
        running: spinner.running
    }

    BusyIcon {
        running: spinner.visible
        size: spinner.size
        lineWidth: 2.2
    }
}
