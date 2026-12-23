import QtQuick
import Pixvitta

// Marks a nightly or development build. A stable one shows nothing.
Rectangle {
    visible: !Build.stable
    width: label.implicitWidth + 16
    height: 20
    radius: 10
    color: Theme.dev

    Accessible.role: Accessible.StaticText
    Accessible.name: tip.text

    Text {
        id: label
        anchors.centerIn: parent
        // The spacing behind the last letter isn't seen.
        anchors.horizontalCenterOffset: font.letterSpacing / 2
        text: Build.nightly ? "NIGHTLY" : "DEV"
        color: "white"
        font.pixelSize: 10
        font.weight: Font.Bold
        font.letterSpacing: 1.2
    }
    HoverHandler { id: hover }
    ToolTip {
        id: tip
        text: (Build.nightly ? qsTr("Nightly build %1") : qsTr("Development build %1")).arg(Build.version)
        visible: hover.hovered
        delay: 500
    }
}
