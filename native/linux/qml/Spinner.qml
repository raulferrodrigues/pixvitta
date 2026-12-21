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

    Icon {
        id: arc
        size: spinner.size
        glyph: "M21 12a9 9 0 1 1-6.219-8.56"
        lineWidth: 2.2

        RotationAnimator on rotation {
            running: spinner.visible
            from: 0
            to: 360
            duration: 800
            loops: Animation.Infinite
        }
    }
}
