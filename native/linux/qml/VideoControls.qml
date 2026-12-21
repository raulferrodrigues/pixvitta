import QtQuick
import Pixvitta

// Playback controls over a video, like the Electron app's: play or pause,
// mute, volume, the time and a seek bar. Lay it over the area the video is
// shown in; clicking there plays or pauses. The bar shows while the pointer
// moves over the area and fades when it rests or leaves, but stays while the
// video is paused, or the pointer is on the bar or holds a slider.
Item {
    id: controls

    required property VideoItem player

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
        cursorShape: controls.revealed ? Qt.ArrowCursor : Qt.BlankCursor
        onClicked: controls.togglePlayback()
    }

    Rectangle {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: bar.height + 56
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

                IconButton {
                    path: controls.showsPaused ? icons.play : icons.pause
                    filled: true
                    onClicked: controls.togglePlayback()
                }
                IconButton {
                    path: volumeSlider.value === 0 ? icons.volumeOff
                        : volumeSlider.value < 0.5 ? icons.volumeLow : icons.volumeHigh
                    onClicked: {
                        const silent = volumeSlider.value === 0
                        if (controls.player.volume === 0)
                            controls.player.volume = 1
                        controls.player.muted = !silent
                    }
                }
                Slider {
                    id: volumeSlider
                    width: 72
                    height: parent.height
                    value: controls.player.muted ? 0 : controls.player.volume
                    color: "#f3f6f7"
                    onMoved: (fraction) => {
                        controls.player.volume = fraction
                        controls.player.muted = fraction === 0
                    }
                }
                Text {
                    leftPadding: 12
                    height: parent.height
                    verticalAlignment: Text.AlignVCenter
                    text: controls.formatTime(controls.player.position) + " / "
                        + controls.formatTime(controls.player.duration)
                    color: "#f3f6f7"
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
                color: "#8cd7ff"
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
                        color: "#f3f6f7"
                        font.pixelSize: 11
                        font.weight: Font.DemiBold
                    }
                }
            }
        }
    }

    // The Electron app's icons, from Lucide (https://lucide.dev, ISC licence).
    QtObject {
        id: icons

        readonly property string speaker: "M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"
        readonly property string play: "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"
        readonly property string pause: "M6 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z M15 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z"
        readonly property string volumeOff: speaker + " M16.5 14.5l5-5 M16.5 9.5l5 5"
        readonly property string volumeLow: speaker + " M16 9a5 5 0 0 1 0 6"
        readonly property string volumeHigh: volumeLow + " M19.364 18.364a9 9 0 0 0 0-12.728"
    }

    component IconButton: Rectangle {
        id: button

        // SVG path data on a 24 by 24 grid.
        property string path
        property bool filled: false
        signal clicked

        width: 34
        height: 34
        anchors.verticalCenter: parent.verticalCenter
        radius: 8
        color: buttonHover.hovered ? "#1fffffff" : "transparent"
        onPathChanged: icon.requestPaint()

        HoverHandler { id: buttonHover }

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: button.clicked()
        }

        Canvas {
            id: icon
            anchors.centerIn: parent
            width: 18
            height: 18
            onPaint: {
                const context = getContext("2d")
                context.reset()
                context.scale(width / 24, height / 24)
                context.lineWidth = 2
                context.lineCap = "round"
                context.lineJoin = "round"
                context.strokeStyle = "#f3f6f7"
                context.fillStyle = "#f3f6f7"
                context.path = button.path
                if (button.filled)
                    context.fill()
                context.stroke()
            }
        }
    }

    // A horizontal track, from 0 to 1, that follows the pointer while it is
    // held. It shows the dragged position at once, before `value` catches up.
    component Slider: Item {
        id: slider

        property real value: 0
        property color color
        // Held by the pointer. Set it to false to end a drag early.
        property bool pressed: false
        // Before 6.10.3, Qt reports hovering on a disabled item too.
        readonly property bool hovered: enabled && sliderHover.hovered
        // Where the pointer is along the track, while pressed or hovered.
        readonly property real pointer: pressed ? dragged : fractionAt(sliderHover.point.position.x)
        property real dragged: 0
        readonly property real shown: Math.max(0, Math.min(1, pressed ? dragged : value))
        signal moved(real fraction)

        function fractionAt(x) {
            return width > 0 ? Math.max(0, Math.min(1, x / width)) : 0
        }

        function drag(x) {
            dragged = fractionAt(x)
            moved(dragged)
        }

        HoverHandler { id: sliderHover }

        MouseArea {
            id: area
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onPressed: (mouse) => {
                slider.pressed = true
                slider.drag(mouse.x)
            }
            onPositionChanged: (mouse) => {
                if (slider.pressed)
                    slider.drag(mouse.x)
            }
            onReleased: slider.pressed = false
            onCanceled: slider.pressed = false
        }

        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: slider.pressed || slider.hovered ? 6 : 4
            radius: height / 2
            color: "#3dffffff"

            Rectangle {
                width: parent.width * slider.shown
                height: parent.height
                radius: parent.radius
                color: slider.color
            }
        }

        Rectangle {
            x: parent.width * slider.shown - width / 2
            anchors.verticalCenter: parent.verticalCenter
            width: 12
            height: 12
            radius: 6
            color: slider.color
        }
    }
}
