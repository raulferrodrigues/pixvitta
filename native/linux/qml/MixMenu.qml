import QtQuick
import Pixvitta

// The context menu of a mix among the recent sources.
Menu {
    id: menu

    // An entry of Viewer.recents.
    property var mix: ({ mix: "", pinned: false })

    MenuItem {
        text: menu.mix.pinned ? qsTr("Unpin") : qsTr("Pin")
        onTriggered: Viewer.pinMix(menu.mix.mix, !menu.mix.pinned)
    }
    MenuItem {
        enabled: menu.mix.pinned
        text: qsTr("Rename…")
        // Once the menu has given the focus back.
        onTriggered: Qt.callLater(() => Ui.renamingMix = menu.mix.mix)
    }
    MenuSeparator {}
    MenuItem {
        text: qsTr("Remove from Recents")
        onTriggered: Viewer.forgetRecent(Viewer.recents.findIndex((entry) => entry.mix === menu.mix.mix))
    }
}
