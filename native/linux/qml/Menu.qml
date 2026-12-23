import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A dropdown or context menu of MenuItems.
T.Menu {
    id: menu

    readonly property FocusMemory memory: FocusMemory { target: menu }

    scale: Ui.scale
    // It would grow away from what it is for.
    onScaleChanged: close()
    transformOrigin: T.Popup.TopLeft
    margins: 8
    padding: 4
    overlap: 0
    implicitWidth: Math.max(178, contentItem.contentItem.childrenRect.width + leftPadding + rightPadding)
    implicitHeight: contentItem.contentHeight + topPadding + bottomPadding
    onAboutToShow: Ui.menuOpen = true
    onAboutToHide: Ui.menuOpen = false

    delegate: MenuItem {}
    contentItem: ListView {
        implicitHeight: contentHeight
        model: menu.contentModel
        interactive: contentHeight > height
        clip: true
        currentIndex: menu.currentIndex
    }
    background: Rectangle {
        color: Theme.popup
        radius: 8
        border.color: "#1cffffff"
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Ui.duration(100) }
    }
}
