import QtQuick
import Pixvitta

// The open collection's media, one file at a time or as a column, with what
// belongs over it: a video's controls, the name of the file and what went
// wrong. Layouts place it and put their own controls around or over it.
Item {
    id: area

    // How much of the bottom a layout covers with its own controls.
    property real bottomInset: 0
    readonly property bool continuous: Viewer.settings.viewMode === Settings.Continuous
    readonly property bool failed: !continuous
        && (Viewer.currentIsVideo ? player.failed : image.status === ImageItem.Failed)
    readonly property rect videoRect: continuous && column.item ? column.item.currentRect
        : player.videoSize.width > 0 ? fit(player.videoSize, Viewer.settings.mediaSize) : Qt.rect(0, 0, width, height)

    // Whether a video's controls are at the bottom, where the name shows.
    readonly property bool controlsAtBottom: player.visible && Viewer.settings.videoControls
        && (!continuous || videoRect.y + videoRect.height > height - 40)

    // The media size is only named so that bindings follow it.
    function fit(size, mediaSize) {
        return Viewer.fit(size, width, height)
    }

    // Whether a key was one for the media: scrolling, zooming or playback.
    function pressKey(event) {
        const modifiers = event.modifiers & ~Qt.KeypadModifier
        const typed = modifiers === Qt.NoModifier || modifiers === Qt.ShiftModifier
        const steps = event.key === Qt.Key_Equal || event.key === Qt.Key_Plus ? 1 : event.key === Qt.Key_Minus ? -1 : 0
        if (modifiers === Qt.ControlModifier && steps !== 0) {
            if (continuous)
                column.item.widen(steps)
            else if (steps > 0)
                image.zoomIn()
            else
                image.zoomOut()
            return true
        }
        if (continuous && typed && column.item.pressKey(event))
            return true
        if (!Viewer.currentIsVideo)
            return false
        if (event.key === Qt.Key_Space || (typed && event.key === Qt.Key_K)) {
            if (!event.isAutoRepeat)
                Ui.togglePlayback()
        } else if (typed && event.key === Qt.Key_J) {
            player.seekBy(-5)
        } else if (typed && event.key === Qt.Key_L) {
            player.seekBy(5)
        } else {
            return false
        }
        return true
    }

    clip: true
    Component.onCompleted: Ui.player = player

    // Also stands in for a video until it starts.
    ImageItem {
        id: image
        anchors.fill: parent
        visible: !area.continuous && !area.failed
        // LoadingOverlay does it for a video from the web.
        source: area.continuous || (!Viewer.currentIsLocal && Viewer.currentIsVideo) ? "" : Viewer.currentId
        video: Viewer.currentIsVideo
        thumbnailOnly: Viewer.currentIsVideo
        neighbours: area.continuous ? [] : Viewer.neighbours
        mediaSize: Viewer.settings.mediaSize

        ZoomGestures {
            anchors.fill: parent
            enabled: !Viewer.currentIsVideo
            image: image
        }
    }

    Loader {
        id: column
        anchors.fill: parent
        active: area.continuous
        sourceComponent: ContinuousView {}
    }

    VideoItem {
        id: player
        x: area.videoRect.x
        y: area.videoRect.y
        // It draws as many pixels as its size, so a larger interface must not
        // stretch it.
        width: area.videoRect.width * Ui.scale
        height: area.videoRect.height * Ui.scale
        scale: 1 / Ui.scale
        transformOrigin: Item.TopLeft
        // Hides after the player has stopped, not before: hiding ends a drag
        // on the seek bar, which would set the video playing again.
        visible: source !== "" && !failed
        source: Viewer.currentIsVideo ? Viewer.currentId : ""
        autoplay: Viewer.settings.videoAutoplay
        looping: Ui.looping
        volume: Viewer.settings.videoVolume
        muted: Viewer.settings.videoMuted
    }

    DesktopPlayback {
        player: player
        minimized: area.Window.visibility === Window.Minimized
    }

    LoadingOverlay {
        anchors.fill: parent
        mediaId: Viewer.currentId
        isVideo: Viewer.currentIsVideo
        running: !Viewer.currentIsLocal && !area.continuous
            && (Viewer.currentIsVideo ? !player.failed && player.videoSize.width <= 0
                                      : image.status === ImageItem.Loading)
    }

    VideoControls {
        id: controls
        x: area.continuous ? area.videoRect.x : 0
        y: area.continuous ? area.videoRect.y : 0
        width: area.continuous ? area.videoRect.width : area.width
        height: area.continuous ? area.videoRect.height : area.height - area.bottomInset
        visible: player.visible && Viewer.settings.videoControls
        player: player
    }

    Spinner {
        anchors.centerIn: parent
        running: Viewer.currentIsLocal && !area.continuous && !Viewer.currentIsVideo && image.status === ImageItem.Loading
    }

    MediaError {
        anchors.centerIn: parent
        visible: area.failed
    }

    DownloadBadge {
        anchors {
            right: parent.right
            bottom: parent.bottom
            rightMargin: 18
            bottomMargin: 18 + area.bottomInset + (area.controlsAtBottom ? 62 : 0)
        }
        downloadState: Viewer.downloads.stateOf(Viewer.currentId, Viewer.downloads.revision)
    }

    FilenameFlash {
        anchors {
            horizontalCenter: parent.horizontalCenter
            bottom: parent.bottom
            bottomMargin: 14 + area.bottomInset + (area.controlsAtBottom ? 62 : 0)
        }
        width: Math.min(720, parent.width - 80)
    }

    MenuGesture {
        onWanted: (position, spot) => {
            if (controls.sliding)
                return
            if (!area.continuous) {
                Ui.menuWanted(Viewer.currentId, Viewer.currentIsVideo, spot)
                return
            }
            const file = column.item.fileAt(position.x, position.y)
            if (file)
                Ui.menuWanted(file.mediaId, file.isVideo, spot)
        }
    }
}
