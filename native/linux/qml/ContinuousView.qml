import QtQuick
import Pixvitta

// The open collection as one long column. The file being looked at is the one
// near the top of the view, and changes as it scrolls; choosing another file
// elsewhere scrolls to it.
Item {
    id: view

    // Where the current file is in this view.
    readonly property rect currentRect: Qt.rect(layout.currentRect.x, layout.currentRect.y - layout.y,
                                                layout.currentRect.width, layout.currentRect.height)

    function widen(steps) {
        // Where it was going is not there at another width.
        scroll.stop()
        layout.widen(steps)
    }

    // Plays a video that is on screen.
    function play(index) {
        scroll.stop()
        layout.lookAt(index)
        Ui.player.paused = false
    }

    // Scrolls for a key. Whether it was one that scrolls.
    function pressKey(event) {
        const page = height * 0.85
        const smooth = !event.isAutoRepeat
        if (event.key === Qt.Key_Down)
            scroll.scrollBy(80, smooth)
        else if (event.key === Qt.Key_Up)
            scroll.scrollBy(-80, smooth)
        else if (event.key === Qt.Key_PageDown)
            scroll.scrollBy(page, smooth)
        else if (event.key === Qt.Key_PageUp)
            scroll.scrollBy(-page, smooth)
        else if (event.key === Qt.Key_Home)
            scroll.scrollTo(0, false)
        else if (event.key === Qt.Key_End)
            scroll.scrollTo(layout.maxY, false)
        // Space keeps playing and pausing while a video is current.
        else if (event.key === Qt.Key_Space && !Viewer.currentIsVideo)
            scroll.scrollBy(event.modifiers & Qt.ShiftModifier ? -page : page, smooth)
        else
            return false
        return true
    }

    // The file at a point, for the context menu. Null between files.
    function fileAt(x, y) {
        const file = files.childAt(x, y)
        return file && file.mediaId ? file : null
    }

    ScrollLayout {
        id: layout
        viewWidth: Math.max(0, view.width - bar.width)
        viewHeight: view.height
        onCurrentChanged: Viewer.index = current
        onLaidOut: (shift) => scroll.shift(shift)
    }

    Connections {
        target: Viewer
        function onCurrentChanged() {
            if (Viewer.index === layout.current)
                return
            scroll.stop()
            layout.goTo(Viewer.index)
        }
    }

    // The rest would be laid out around the file at the top, which can push a
    // video further down off the screen.
    Connections {
        target: Ui
        function onFullscreenChanged() {
            if (!Viewer.currentIsVideo)
                return
            scroll.stop()
            layout.goTo(layout.current)
        }
    }

    ScrollArea {
        id: scroll
        anchors.fill: parent
        position: layout.y
        maximum: layout.maxY
        onMoved: (position) => layout.scrollTo(position)
        onZoomed: (distance, touchpad) => {
            stop()
            if (touchpad)
                layout.touchpadZoom(distance)
            else
                layout.wheelZoom(distance / 120)
        }
    }

    Item {
        id: files
        anchors.fill: parent

        Repeater {
            model: layout
            delegate: Rectangle {
                id: file

                required property int itemIndex
                required property string mediaId
                required property string name
                required property bool isVideo
                required property rect rect

                x: rect.x
                y: rect.y - layout.y
                width: rect.width
                height: rect.height
                color: picture.status === ImageItem.Ready ? "transparent" : "#0affffff"

                ImageItem {
                    id: picture
                    anchors.fill: parent
                    source: file.mediaId
                    video: file.isVideo
                    mediaSize: Settings.FitWindow
                    onContentSizeChanged: layout.setItemSize(file.itemIndex, contentSize)
                }
                LoadingOverlay {
                    anchors.fill: parent
                    mediaId: file.mediaId
                    isVideo: file.isVideo
                    running: !Viewer.isLocal(file.mediaId) && picture.status === ImageItem.Loading
                }
                // The controls of a video that isn't the current one yet: it
                // becomes that, and plays, where it is.
                MouseArea {
                    anchors.fill: parent
                    visible: file.isVideo && file.itemIndex !== layout.current && Viewer.settings.videoControls
                        && picture.status === ImageItem.Ready
                    onClicked: {
                        if (!scroll.caught)
                            view.play(file.itemIndex)
                    }

                    Rectangle {
                        anchors {
                            left: parent.left
                            right: parent.right
                            bottom: parent.bottom
                        }
                        height: Math.min(parent.height, 118)
                        gradient: Gradient {
                            GradientStop { position: 0; color: "transparent" }
                            GradientStop { position: 1; color: "#b8000000" }
                        }
                    }
                    IconButton {
                        x: 12
                        y: parent.height - 61
                        width: 34
                        height: 34
                        radius: 8
                        glyph: Icons.play
                        iconSize: 18
                        filled: true
                        color: Theme.text
                        focusPolicy: Qt.NoFocus
                        text: qsTr("Play")
                        onClicked: view.play(file.itemIndex)
                    }
                }
                Text {
                    anchors.centerIn: parent
                    visible: picture.status === ImageItem.Failed
                    width: parent.width - 32
                    text: qsTr("Could not load %1.").arg(file.name)
                    textFormat: Text.PlainText
                    color: Theme.state
                    font.pixelSize: 13
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                }
            }
        }
    }

    ScrollBar {
        id: bar
        anchors {
            top: parent.top
            right: parent.right
            bottom: parent.bottom
        }
        position: layout.y
        maximum: layout.maxY
        view: view.height
        onMoved: (position) => {
            scroll.stop()
            layout.scrollTo(position)
        }
    }
}
