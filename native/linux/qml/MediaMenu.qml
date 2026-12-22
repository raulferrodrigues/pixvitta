import QtQuick
import Pixvitta

// The context menu of an item. One from the web has no file of its own to
// copy or show.
Menu {
    id: menu

    property string mediaId
    property bool isVideo: false
    property bool isLocal: false

    MenuItem {
        visible: !menu.isVideo
        height: visible ? implicitHeight : 0
        text: qsTr("Copy Image")
        onTriggered: Viewer.copyImage(menu.mediaId)
    }
    LocalItem {
        text: qsTr("Copy File")
        onTriggered: Viewer.copyFile(menu.mediaId)
    }
    LocalItem {
        text: qsTr("Copy Path")
        onTriggered: Viewer.copyPath(menu.mediaId)
    }
    MenuSeparator {
        visible: menu.isLocal
        height: visible ? implicitHeight : 0
    }
    LocalItem {
        text: qsTr("Show in Folder")
        onTriggered: Viewer.showInFolder(menu.mediaId)
    }

    component LocalItem: MenuItem {
        visible: menu.isLocal
        height: visible ? implicitHeight : 0
    }
}
