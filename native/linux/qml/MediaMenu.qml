import QtQuick
import Pixvitta

// The context menu of an item. One from the web has an address, and no file
// of its own to show.
Menu {
    id: menu

    property string mediaId
    property bool isVideo: false
    property bool isLocal: false

    WebItem {
        text: qsTr("Download File")
        onTriggered: Viewer.download(menu.mediaId)
    }
    MenuSeparator {
        visible: !menu.isLocal
    }
    MenuItem {
        visible: !menu.isVideo
        text: qsTr("Copy Image")
        onTriggered: Viewer.copyImage(menu.mediaId)
    }
    MenuItem {
        text: qsTr("Copy File")
        onTriggered: Viewer.copyFile(menu.mediaId)
    }
    LocalItem {
        text: qsTr("Copy Path")
        onTriggered: Viewer.copyPath(menu.mediaId)
    }
    WebItem {
        text: qsTr("Copy Media URL")
        onTriggered: Viewer.copyLink(menu.mediaId)
    }
    MenuSeparator {
        visible: menu.isLocal
    }
    LocalItem {
        text: qsTr("Show in Folder")
        onTriggered: Viewer.showInFolder(menu.mediaId)
    }

    component WebItem: MenuItem {
        visible: !menu.isLocal
    }
    component LocalItem: MenuItem {
        visible: menu.isLocal
    }
}
