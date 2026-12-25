import QtQuick
import QtQuick.Templates as T

// What every button does, whatever it looks like: Tab reaches it, and Enter
// clicks it like Space does.
T.AbstractButton {
    focusPolicy: Qt.TabFocus
    hoverEnabled: true
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    HoverHandler { cursorShape: Qt.PointingHandCursor }
}
