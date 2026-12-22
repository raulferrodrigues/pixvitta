import QtQuick
import Pixvitta

// How the download of an item is doing, over its picture. Nothing while it
// waits for its turn or there is none.
Rectangle {
    id: badge

    // A Downloads.State.
    required property int downloadState
    property real size: 30

    width: size
    height: size
    radius: size / 2
    visible: downloadState > Downloads.Queued
    color: downloadState === Downloads.Complete ? "#1f9d55" : downloadState === Downloads.Failed ? "#b93838" : "#c70d1114"

    BusyIcon {
        anchors.centerIn: parent
        running: badge.visible && badge.downloadState === Downloads.Active
        size: Math.round(badge.size * 0.62)
        lineWidth: 3
    }
    Icon {
        anchors.centerIn: parent
        visible: badge.downloadState > Downloads.Active
        glyph: badge.downloadState === Downloads.Complete ? Icons.check : Icons.alert
        size: Math.round(badge.size * 0.62)
        lineWidth: 3
    }

    NumberAnimation on scale {
        running: badge.visible
        from: 0.7
        to: 1
        duration: Ui.duration(160)
        easing.type: Easing.OutCubic
    }
}
