import QtQuick
import Pixvitta

// Controls that fade while the pointer is away from them, if `autoHide` is
// on, and come back when it is near or one of them has the keyboard focus.
FocusScope {
    id: zone

    property bool autoHide: false
    // How visible it is when it comes back.
    property real revealedOpacity: 1
    // How far outside it the pointer still counts as near.
    property real margin: 24
    readonly property bool near: {
        if (!Ui.pointerInside)
            return false
        const at = mapFromItem(null, Ui.pointer.x, Ui.pointer.y)
        return at.x >= -margin && at.x <= width + margin && at.y >= -margin && at.y <= height + margin
    }
    readonly property bool held: near || activeFocus || (Ui.menuOpen && lingering)
    property bool lingering: true
    readonly property bool revealed: !autoHide || held || lingering

    onHeldChanged: lingering = true
    onAutoHideChanged: lingering = true
    opacity: !revealed ? 0 : autoHide ? revealedOpacity : 1

    Behavior on opacity {
        NumberAnimation { duration: Theme.fadeTime; easing.type: Easing.OutCubic }
    }

    Timer {
        interval: Theme.revealTime
        running: zone.autoHide && zone.lingering && !zone.held
        onTriggered: zone.lingering = false
    }
}
