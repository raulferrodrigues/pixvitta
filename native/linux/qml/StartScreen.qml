import QtQuick
import QtQuick.Templates as T
import Pixvitta

// What shows until a source is open: ways to open one, and the recent ones.
Item {
    id: screen

    // A light from above and a fainter one from below.
    Canvas {
        function light(context, y, across, down, inner, outer) {
            context.save()
            context.translate(width / 2, y)
            context.scale(across * width, down * height)
            const gradient = context.createRadialGradient(0, 0, 0, 0, 0, 0.7)
            gradient.addColorStop(0, inner)
            gradient.addColorStop(1, outer)
            context.fillStyle = gradient
            context.fillRect(-1, -1, 2, 2)
            context.restore()
        }

        anchors.fill: parent
        visible: Viewer.settings.glowEffects
        onPaint: {
            const context = getContext("2d")
            context.reset()
            light(context, height, 0.6, 0.5, "rgba(124, 58, 237, 0.05)", "rgba(124, 58, 237, 0)")
            light(context, 0, 0.7, 0.55, "rgba(140, 215, 255, 0.07)", "rgba(140, 215, 255, 0)")
        }
    }

    Column {
        anchors.centerIn: parent
        width: Math.min(720, parent.width - 48)
        spacing: 24

        Item {
            width: parent.width
            height: 56

            Image {
                id: icon
                width: 56
                height: 56
                source: "../icon.png"
                sourceSize: Qt.size(112, 112)
                mipmap: true
            }
            Column {
                id: heading
                anchors {
                    left: icon.right
                    leftMargin: 16
                    right: buttons.left
                    rightMargin: 16
                    verticalCenter: parent.verticalCenter
                }
                spacing: 4

                Row {
                    spacing: 12

                    Text {
                        id: name
                        width: Math.min(implicitWidth, heading.width)
                        elide: Text.ElideRight
                        text: Build.name
                        color: Theme.heading
                        font.pixelSize: 30
                        font.weight: Font.Bold
                        lineHeight: 33
                        lineHeightMode: Text.FixedHeight
                    }
                    FlavorBadge {
                        visible: !Build.stable && name.implicitWidth + parent.spacing + width <= heading.width
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }
                Text {
                    text: "v" + Build.version
                    color: Theme.recentPath
                    font.pixelSize: 12
                }
            }
            Row {
                id: buttons
                anchors {
                    right: parent.right
                    verticalCenter: parent.verticalCenter
                }
                spacing: 8

                PrimaryButton {
                    glyph: Icons.folderOpen
                    iconSize: 18
                    text: qsTr("Open Folder")
                    onClicked: Ui.folderWanted()

                    // The shadow of a smaller button a little below this one.
                    Canvas {
                        z: -1
                        anchors.fill: parent
                        anchors.margins: -30
                        visible: Viewer.settings.glowEffects
                        onPaint: {
                            const context = getContext("2d")
                            context.reset()
                            context.shadowColor = Theme.glowStrong
                            context.shadowBlur = 20
                            context.shadowOffsetY = 6
                            context.fillStyle = Theme.panel
                            context.roundedRect(36, 36, width - 72, height - 72, 3, 3)
                            context.fill()
                        }
                    }
                }
                ControlButtons.OpenSettings {
                    width: 44
                    height: 44
                    radius: 8
                    color: Theme.text
                    fill: Theme.panel
                    outline: Theme.controlBorder
                }
            }
        }

        Rectangle {
            width: parent.width
            height: web.height + 32
            radius: 12
            color: Theme.recent
            border.color: Theme.border

            Column {
                id: web
                x: 16
                y: 16
                width: parent.width - 32
                spacing: 10

                Heading { text: qsTr("Open from the web") }
                WebForm {
                    id: form
                    width: parent.width
                }
            }
        }

        Column {
            width: parent.width
            spacing: 10

            Heading {
                leftPadding: 4
                text: qsTr("Recent sources")
            }
            Rectangle {
                width: parent.width
                height: 68
                visible: Viewer.recents.length === 0
                radius: 12
                color: "transparent"
                border.color: Theme.recentBorder

                Text {
                    anchors.centerIn: parent
                    text: qsTr("No recent sources yet.")
                    color: Theme.empty
                    font.pixelSize: 14
                }
            }
            Item {
                width: parent.width
                height: Math.min(list.contentHeight, Math.max(122, screen.height - 430))
                visible: Viewer.recents.length > 0

                ListView {
                    id: list

                    // Before a row that has the keyboard focus goes.
                    function focusNear(place) {
                        const next = place + 1 < count ? place : place - 1
                        Qt.callLater(() => {
                            if (next >= 0) {
                                // Makes the row, if it was out of view.
                                positionViewAtIndex(next, ListView.Contain)
                                const row = itemAtIndex(next)
                                row.forceActiveFocus(Qt.TabFocusReason)
                                // The list focuses its first row by itself,
                                // for a reason that doesn't show.
                                row.focusReason = Qt.TabFocusReason
                            } else {
                                form.focusField()
                            }
                        })
                    }

                    anchors.fill: parent
                    spacing: 6
                    interactive: false
                    clip: contentHeight > height
                    model: Viewer.recents
                    delegate: RecentRow { width: ListView.view.width }
                }
                ScrollArea {
                    id: scroll
                    anchors.fill: parent
                    z: -1
                    position: list.contentY
                    maximum: Math.max(0, list.contentHeight - list.height)
                    onMoved: (position) => list.contentY = position
                }
                ScrollBar {
                    anchors {
                        top: parent.top
                        left: parent.right
                        bottom: parent.bottom
                    }
                    position: scroll.position
                    maximum: scroll.maximum
                    view: list.height
                    onMoved: (position) => scroll.scrollTo(position, false)
                }
            }
        }
    }

    component Heading: Text {
        color: Theme.section
        font.pixelSize: 11
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.9
    }

    component RecentRow: T.AbstractButton {
        id: row

        required property var modelData
        required property int index
        readonly property bool isMix: modelData.mix !== ""
        readonly property bool renaming: isMix && Ui.renamingMix === modelData.mix

        height: 58
        hoverEnabled: true
        focusPolicy: Qt.TabFocus
        text: modelData.title
        Accessible.description: modelData.detail
        onRenamingChanged: Qt.callLater(() => Ui.focusRenamed(row.modelData, row))
        Component.onCompleted: Ui.focusRenamed(modelData, row)
        onClicked: Viewer.openRecent(index)
        onVisualFocusChanged: {
            if (visualFocus)
                ListView.view.positionViewAtIndex(index, ListView.Contain)
        }
        Keys.onReturnPressed: click()
        Keys.onEnterPressed: click()
        Keys.onDeletePressed: {
            list.focusNear(index)
            Viewer.forgetRecent(index)
        }
        Keys.onPressed: (event) => event.accepted = isMix && Ui.pressMixKey(event, modelData, row)

        HoverHandler { cursorShape: Qt.PointingHandCursor }
        MenuGesture {
            enabled: row.isMix
            onWanted: (position, spot) => Ui.mixMenuWanted(row.modelData, spot)
        }

        background: Rectangle {
            radius: 12
            color: row.hovered ? Theme.recentHover : Theme.recent
            border.width: row.visualFocus ? 2 : 1
            border.color: row.visualFocus ? Theme.accent : Theme.recentBorder
        }
        contentItem: Item {
            Rectangle {
                id: badge
                x: 12
                anchors.verticalCenter: parent.verticalCenter
                width: 34
                height: 34
                radius: 8
                color: Theme.highlight

                Icon {
                    anchors.centerIn: parent
                    glyph: row.isMix ? Icons.layers : row.modelData.web ? Icons.web : Icons.folderOpen
                    color: Theme.muted
                }
            }
            Column {
                anchors {
                    left: badge.right
                    leftMargin: 12
                    right: pin.visible ? pin.left : forget.left
                    rightMargin: 12
                    verticalCenter: parent.verticalCenter
                }
                spacing: 3

                Loader {
                    width: parent.width
                    active: row.renaming
                    visible: active
                    sourceComponent: MixNameField { mix: row.modelData; font.pixelSize: 14 }
                }
                Text {
                    width: parent.width
                    visible: !row.renaming
                    text: row.modelData.title
                    textFormat: Text.PlainText
                    color: Theme.recentText
                    font.pixelSize: 14
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    width: parent.width
                    text: row.modelData.detail
                    textFormat: Text.PlainText
                    color: Theme.recentPath
                    font.pixelSize: 12
                    elide: row.isMix ? Text.ElideRight : Text.ElideMiddle
                }
            }
            IconButton {
                id: pin
                anchors {
                    right: forget.left
                    verticalCenter: parent.verticalCenter
                }
                visible: row.isMix
                // The menu does it from the keyboard.
                focusPolicy: Qt.NoFocus
                opacity: row.modelData.pinned || row.hovered || hovered ? 1 : 0
                glyph: Icons.pin
                iconSize: 15
                filled: row.modelData.pinned
                color: row.modelData.pinned ? Theme.accent : Theme.muted
                text: row.modelData.pinned ? qsTr("Unpin") : qsTr("Pin")
                onClicked: Viewer.pinMix(row.modelData.mix, !row.modelData.pinned)
            }
            IconButton {
                id: forget
                anchors {
                    right: parent.right
                    rightMargin: 12
                    verticalCenter: parent.verticalCenter
                }
                // Delete does it from the keyboard.
                focusPolicy: Qt.NoFocus
                opacity: row.hovered || hovered ? 1 : 0
                glyph: Icons.close
                iconSize: 15
                text: qsTr("Remove from recent sources")
                onClicked: Viewer.forgetRecent(row.index)
            }
        }
    }
}
