import QtQuick
import QtQuick.Templates as T
import Pixvitta

// A dropdown over `model`, a list of {text, value}. Bind `selected` to the
// value it shows, and change that on `chosen`.
T.ComboBox {
    id: control

    property int selected
    signal chosen(int value)

    function openList(event) {
        event.accepted = !popup.visible
        popup.open()
    }

    implicitWidth: 192
    implicitHeight: 32
    leftPadding: 10
    rightPadding: 32
    textRole: "text"
    valueRole: "value"
    focusPolicy: Qt.TabFocus
    hoverEnabled: true
    currentIndex: model.findIndex((option) => option.value === selected)
    onActivated: (index) => {
        chosen(model[index].value)
        currentIndex = Qt.binding(() => model.findIndex((option) => option.value === selected))
    }
    // Return opens the list. Once it is open, the ComboBox takes Return
    // itself and chooses the highlighted option.
    Keys.onReturnPressed: (event) => openList(event)
    Keys.onEnterPressed: (event) => openList(event)

    HoverHandler { cursorShape: Qt.PointingHandCursor }

    background: Rectangle {
        radius: 8
        color: Theme.control
        border.color: control.visualFocus ? Theme.accent
            : control.hovered || control.popup.visible ? Theme.tileBorderHover : Theme.controlBorder
    }
    contentItem: Text {
        text: control.displayText
        color: Theme.text
        font.pixelSize: 14
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    indicator: Icon {
        x: control.width - width - 9
        y: (control.height - height) / 2
        glyph: Icons.chevronDown
        size: 16
        color: Theme.muted
    }
    delegate: MenuItem {
        required property var modelData
        required property int index

        width: ListView.view.width
        text: modelData.text
        checked: control.currentIndex === index
        highlighted: control.highlightedIndex === index
    }
    popup: T.Popup {
        scale: Ui.scale
        onScaleChanged: close()
        transformOrigin: T.Popup.TopLeft
        y: control.height + 4
        width: control.width
        height: contentItem.implicitHeight + topPadding + bottomPadding
        margins: 8
        padding: 4
        contentItem: ListView {
            implicitHeight: contentHeight
            model: control.popup.visible ? control.delegateModel : null
            currentIndex: control.highlightedIndex
            interactive: contentHeight > height
            clip: true
        }
        background: Rectangle {
            color: Theme.popup
            radius: 8
            border.color: "#1cffffff"
        }
    }
}
