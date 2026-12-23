import QtQuick
import Pixvitta

// A small ring that turns while something is being fetched.
Icon {
    id: ring

    required property bool running

    visible: running
    glyph: Icons.busy

    RotationAnimator on rotation {
        running: ring.visible
        from: 0
        to: 360
        duration: 800
        loops: Animation.Infinite
    }
}
