import QtQuick
import QtQuick.Templates as T
import Pixvitta

// The name of the open mix, to click or press F2 on to change it.
Item {
    id: name

    // Null while there is none.
    property var mix
    readonly property bool renaming: visible && mix !== null && Ui.renamingMix === mix.mix

    onRenamingChanged: Qt.callLater(() => Ui.focusRenamed(name.mix, button))

    T.AbstractButton {
        id: button
        anchors.fill: parent
        visible: !field.active
        hoverEnabled: true
        focusPolicy: Qt.TabFocus
        text: name.mix ? name.mix.title : ""
        Accessible.name: qsTr("Rename %1").arg(text)
        onClicked: Ui.renamingMix = name.mix.mix
        Keys.onReturnPressed: click()
        Keys.onEnterPressed: click()
        Keys.onPressed: (event) => event.accepted = Ui.pressMixKey(event, name.mix, button)

        HoverHandler { cursorShape: Qt.IBeamCursor }

        background: Rectangle {
            radius: 4
            color: button.hovered ? Theme.panelHover : "transparent"

            FocusRing { visible: button.visualFocus; gap: 0; radius: 4 }
        }
        contentItem: Text {
            leftPadding: 4
            rightPadding: 4
            text: button.text
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: 12
            font.weight: Font.DemiBold
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
    }
    Loader {
        id: field
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        active: name.renaming
        sourceComponent: MixNameField { mix: name.mix }
    }
}
