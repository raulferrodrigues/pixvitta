import QtQuick
import QtQuick.Templates as T
import Pixvitta

// Names a pinned mix, in place of its title: load it while Ui.renamingMix is
// the mix. Enter or leaving it saves the name, and Escape doesn't.
T.TextField {
    id: field

    required property var mix

    function finish(save) {
        // Leaving it comes after Enter and Escape too.
        if (Ui.renamingMix !== mix.mix)
            return
        const [id, name] = [mix.mix, text]
        if (activeFocus)
            Ui.renamedMix = id
        Ui.renamingMix = ""
        if (save)
            Viewer.renameMix(id, name)
    }

    implicitHeight: contentHeight + 4
    leftPadding: 4
    rightPadding: 4
    color: Theme.text
    selectionColor: Theme.accent
    selectedTextColor: Theme.background
    font.pixelSize: 12
    font.weight: Font.DemiBold
    maximumLength: 120
    selectByMouse: true
    text: mix.title
    Accessible.name: qsTr("Name of the mix")
    Component.onCompleted: {
        forceActiveFocus()
        selectAll()
    }
    onAccepted: finish(true)
    onActiveFocusChanged: if (!activeFocus) finish(true)
    Keys.onEscapePressed: finish(false)

    background: Rectangle {
        radius: 4
        color: "#38000000"
        border.color: Theme.accent
    }
}
