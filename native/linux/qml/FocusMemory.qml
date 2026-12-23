import QtQuick

// Gives the keyboard focus back after a dialog or a menu to what had it before.
Connections {
    id: memory

    property Item before
    property bool shown: false

    required target

    function onAboutToShow() {
        before = target.parent.Window.activeFocusItem
        shown = before !== null && before.visualFocus === true
    }
    function onClosed() {
        if (before && before.visible && before.enabled)
            before.forceActiveFocus(shown ? Qt.TabFocusReason : Qt.PopupFocusReason)
        before = null
    }
}
