import QtQuick
import Pixvitta

// Playback controls over a video, like the Electron app's: play or pause,
// mute, volume, the time, fullscreen and a seek bar. Lay it over the area the
// video is shown in; clicking there plays or pauses. The bar shows while the
// pointer moves over the area and fades when it rests or leaves, but stays
// while the video is paused, the pointer is on the bar or holds a slider, or
// one of its controls has the keyboard focus.
//
// The volume and mute are settings, so the player follows those.
Item {
    id: controls

    required property VideoItem player

    // Dragging the seek bar pauses the video, but it still shows as playing.
    property bool resumesAfterScrub: false
    readonly property bool showsPaused: player.paused && !resumesAfterScrub
    property bool awake: true
    readonly property string time: formatTime(player.position) + " / " + formatTime(player.duration)
    readonly property bool hovered: Ui.pointerNear(controls, 0)
    // One of the sliders is held.
    readonly property bool sliding: seekSlider.pressed || volumeSlider.pressed
    readonly property bool revealed: awake || showsPaused || Ui.pointerNear(bar, 0)
        || bar.activeFocus || sliding

    onHoveredChanged: {
        if (!hovered)
            awake = false
    }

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

    Connections {
        target: Ui.pointer
        function onMoved() {
            if (controls.hovered)
                controls.wake()
        }
    }

    MouseArea {
        anchors.fill: parent
        cursorShape: controls.revealed ? Qt.ArrowCursor : Qt.BlankCursor
        onClicked: controls.togglePlayback()
    }

    Rectangle {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: Math.min(parent.height, bar.height + 56)
        opacity: controls.revealed ? 1 : 0
        gradient: Gradient {
            GradientStop { position: 0; color: "transparent" }
            GradientStop { position: 1; color: "#b8000000" }
        }

        Behavior on opacity {
            NumberAnimation { duration: Ui.duration(200) }
        }

        FocusScope {
            id: bar
            anchors {
                left: parent.left
                right: parent.right
                bottom: parent.bottom
                leftMargin: 12
                rightMargin: 12
            }
            height: 62

            // Keeps clicks between the controls from reaching the video.
            MouseArea { anchors.fill: parent }

            Row {
                // Hidden, it could keep the keyboard focus.
                enabled: controls.visible
                height: 36
                spacing: 2

                BarButton {
                    glyph: controls.showsPaused ? Icons.play : Icons.pause
                    filled: true
                    text: controls.showsPaused ? qsTr("Play") : qsTr("Pause")
                    onClicked: controls.togglePlayback()
                }
                BarButton {
                    id: mute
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
                // Slides out from the button beside it.
                Slider {
                    id: volumeSlider

                    readonly property bool out: pressed || activeFocus || Ui.pointerNear(mute, 0)
                        || (width > 0 && Ui.pointerNear(volumeSlider, 4))

                    width: out ? 72 : 0
                    height: parent.height
                    opacity: out ? 1 : 0
                    value: controls.player.muted ? 0 : controls.player.volume
                    step: 0.05
                    name: qsTr("Volume")
                    valueText: Math.round(value * 100) + "%"
                    color: Theme.text
                    onMoved: (fraction) => {
                        Viewer.settings.videoVolume = fraction
                        Viewer.settings.videoMuted = fraction === 0
                    }

                    Behavior on width {
                        NumberAnimation { duration: Ui.duration(160); easing.type: Easing.OutCubic }
                    }
                    Behavior on opacity {
                        NumberAnimation { duration: Ui.duration(120) }
                    }
                }
                Item { width: 8; height: 1 }
                DigitText {
                    anchors.verticalCenter: parent.verticalCenter
                    // A small video in continuous scroll has no room for it.
                    visible: bar.width > 260
                    text: controls.time
                    color: Theme.text
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }
            }
            BarButton {
                anchors {
                    verticalCenter: undefined
                    right: parent.right
                }
                y: 1
                enabled: controls.visible
                glyph: Ui.fullscreen ? Icons.exitFullscreen : Icons.fullscreen
                iconSize: 17
                text: Ui.fullscreen ? qsTr("Exit fullscreen") : qsTr("Fullscreen")
                onClicked: Ui.fullscreen = !Ui.fullscreen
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
                step: duration > 0 ? 5 / duration : 0
                name: qsTr("Seek")
                valueText: controls.time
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

                    DigitText {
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
