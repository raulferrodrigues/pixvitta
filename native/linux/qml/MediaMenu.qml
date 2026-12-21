import QtQuick
import Pixvitta

// The context menu of a file.
Menu {
    id: menu

    property string mediaId
    property bool isVideo: false

    MenuItem {
        visible: !menu.isVideo
        height: visible ? implicitHeight : 0
        text: qsTr("Copy Image")
        onTriggered: Viewer.copyImage(menu.mediaId)
    }
    MenuItem {
        text: qsTr("Copy File")
        onTriggered: Viewer.copyFile(menu.mediaId)
    }
    MenuItem {
        text: qsTr("Copy Path")
        onTriggered: Viewer.copyPath(menu.mediaId)
    }
    MenuSeparator {}
    MenuItem {
        text: qsTr("Show in Folder")
        onTriggered: Viewer.showInFolder(menu.mediaId)
    }
}
