import QtQuick
import Pixvitta

// Playback controls over a video, like the Electron app's: play or pause,
// mute, volume, the time and a seek bar. Lay it over the area the video is
// shown in; clicking there plays or pauses. The bar shows while the pointer
// moves over the area and fades when it rests or leaves, but stays while the
// video is paused, or the pointer is on the bar or holds a slider.
//
// The volume and mute are settings, so the player follows those.
Item {
    id: controls

    required property VideoItem player
    // Without the bar, clicking still plays and pauses.
    property bool showBar: true

    // Dragging the seek bar pauses the video, but it still shows as playing.
    property bool resumesAfterScrub: false
    readonly property bool showsPaused: player.paused && !resumesAfterScrub
    property bool awake: true
    readonly property bool revealed: awake || showsPaused || barHover.hovered
        || seekSlider.pressed || volumeSlider.pressed

    function wake() {
        awake = true
        idle.restart()
    }

    function togglePlayback() {
        player.paused = !player.paused
    }

    function formatTime(seconds) {
        const total = Math.max(0, Math.floor(seconds))
        const hours = Math.floor(total / 3600)
        const minutes = Math.floor((total % 3600) / 60)
        const rest = String(total % 60).padStart(2, "0")
        return hours > 0 ? hours + ":" + String(minutes).padStart(2, "0") + ":" + rest : minutes + ":" + rest
    }

    Timer {
        id: idle
        interval: 1200
        running: true
        onTriggered: controls.awake = false
    }

    Connections {
        target: controls.player
        function onSourceChanged() {
            // A drag belongs to the video it started on.
            controls.resumesAfterScrub = false
            seekSlider.pressed = false
            controls.wake()
        }
    }

    HoverHandler {
        property point last

        // Qt also reports a pointer that is resting when the scene changes
        // under it, as it does while a video plays.
        onPointChanged: {
            const at = point.scenePosition
            if (!hovered || (at.x === last.x && at.y === last.y))
                return
            last = Qt.point(at.x, at.y)
            controls.wake()
        }
        onHoveredChanged: {
            if (!hovered)
                controls.awake = false
        }
    }

    MouseArea {
        anchors.fill: parent
        cursorShape: controls.revealed || !controls.showBar ? Qt.ArrowCursor : Qt.BlankCursor
        onClicked: controls.togglePlayback()
    }

    Rectangle {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: Math.min(parent.height, bar.height + 56)
        visible: controls.showBar
        opacity: controls.revealed ? 1 : 0
        gradient: Gradient {
            GradientStop { position: 0; color: "transparent" }
            GradientStop { position: 1; color: "#b8000000" }
        }

        Behavior on opacity {
            NumberAnimation { duration: 200 }
        }

        Item {
            id: bar
            anchors {
                left: parent.left
                right: parent.right
                bottom: parent.bottom
                leftMargin: 12
                rightMargin: 12
            }
            height: 62
            enabled: controls.revealed

            HoverHandler { id: barHover }

            // Keeps clicks between the controls from reaching the video.
            MouseArea { anchors.fill: parent }

            Row {
                height: 36
                spacing: 4

                BarButton {
                    glyph: controls.showsPaused ? Icons.play : Icons.pause
                    filled: true
                    text: controls.showsPaused ? qsTr("Play") : qsTr("Pause")
                    onClicked: controls.togglePlayback()
                }
                BarButton {
                    glyph: volumeSlider.value === 0 ? Icons.volumeOff
                        : volumeSlider.value < 0.5 ? Icons.volumeLow : Icons.volumeHigh
                    text: volumeSlider.value === 0 ? qsTr("Unmute") : qsTr("Mute")
                    onClicked: {
                        const silent = volumeSlider.value === 0
                        if (Viewer.settings.videoVolume === 0)
                            Viewer.settings.videoVolume = 1
                        Viewer.settings.videoMuted = !silent
                    }
                }
                Slider {
                    id: volumeSlider
                    width: 72
                    height: parent.height
                    value: controls.player.muted ? 0 : controls.player.volume
                    color: Theme.text
                    onMoved: (fraction) => {
                        Viewer.settings.videoVolume = fraction
                        Viewer.settings.videoMuted = fraction === 0
                    }
                }
                Text {
                    leftPadding: 12
                    height: parent.height
                    verticalAlignment: Text.AlignVCenter
                    text: controls.formatTime(controls.player.position) + " / "
                        + controls.formatTime(controls.player.duration)
                    color: Theme.text
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }
            }

            Slider {
                id: seekSlider

                readonly property real duration: controls.player.duration

                anchors {
                    left: parent.left
                    right: parent.right
                    bottom: parent.bottom
                    bottomMargin: 6
                }
                height: 16
                enabled: duration > 0
                value: duration > 0 ? controls.player.position / duration : 0
                color: Theme.accent
                onPressedChanged: {
                    if (pressed) {
                        controls.resumesAfterScrub = !controls.player.paused
                        controls.player.paused = true
                    } else if (controls.resumesAfterScrub) {
                        controls.resumesAfterScrub = false
                        controls.player.paused = false
                    }
                }
                onMoved: (fraction) => controls.player.seek(fraction * duration)

                // The time under the pointer.
                Rectangle {
                    visible: seekSlider.pressed || seekSlider.hovered
                    x: Math.max(0, Math.min(parent.width - width, seekSlider.pointer * parent.width - width / 2))
                    y: -height - 4
                    width: preview.width + 14
                    height: 20
                    radius: 6
                    color: "#f017191b"

                    Text {
                        id: preview
                        anchors.centerIn: parent
                        text: controls.formatTime(seekSlider.pointer * seekSlider.duration)
                        color: Theme.text
                        font.pixelSize: 11
                        font.weight: Font.DemiBold
                    }
                }
            }
        }
    }

    component BarButton: IconButton {
        width: 34
        height: 34
        anchors.verticalCenter: parent.verticalCenter
        radius: 8
        iconSize: 18
        color: Theme.text
    }
}
