import QtQuick
import QtQuick.Templates as T
import Pixvitta

// The sources the open collection is made of, in the order their items take
// turns, and ways to add another: an address, a folder, or a recent source.
// Recent mixes are here too, but open in place of the collection.
Rectangle {
    id: panel

    // Room for controls that lie over its top.
    property real topInset: 0
    // The open mix as the recent ones have it. Null while it isn't saved.
    readonly property var mix: Viewer.recents.find((entry) => entry.open && entry.mix !== "") ?? null
    // Recent ones that aren't in the collection, with their place in the list.
    readonly property var others: Viewer.recents
        .map((entry, index) => ({ entry: entry, index: index }))
        .filter((recent) => !recent.entry.open)

    color: Theme.background

    // Keeps clicks from reaching the media.
    MouseArea { anchors.fill: parent }

    Item {
        id: header
        y: panel.topInset
        width: parent.width - 1
        height: 40

        Text {
            id: title
            x: 12
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Sources")
            color: Theme.text
            font.pixelSize: 13
            font.weight: Font.DemiBold
        }
        Text {
            anchors {
                left: title.right
                leftMargin: 7
                baseline: title.baseline
            }
            visible: Viewer.sources.length > 1
            text: Viewer.sources.length
            color: Theme.section
            font.pixelSize: 12
            font.weight: Font.Medium
        }
        IconButton {
            anchors {
                right: parent.right
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            width: 26
            height: 26
            glyph: Icons.close
            iconSize: 15
            color: Theme.section
            text: qsTr("Hide sources")
            onClicked: Ui.sourcesVisible = false
        }
    }

    AddSourceField {
        id: field
        x: 12
        anchors.top: header.bottom
        anchors.topMargin: 2
        width: parent.width - 25
    }
    Rectangle {
        id: line
        anchors.top: field.bottom
        anchors.topMargin: 12
        width: parent.width
        height: 1
        color: Theme.borderSubtle
    }

    Flickable {
        id: view
        anchors {
            top: line.bottom
            left: parent.left
            right: parent.right
            rightMargin: 1
            bottom: parent.bottom
        }
        contentHeight: content.height + 8
        interactive: false
        clip: true

        // Scrolls what has the keyboard focus into view.
        function reveal(item) {
            const top = item.mapToItem(content, 0, 0).y
            const to = Math.min(top - 8, Math.max(contentY, top + item.height + 8 - height))
            scroll.scrollTo(to, false)
        }

        Column {
            id: content
            x: 6
            width: parent.width - 12

            Item {
                width: parent.width
                height: 38

                Heading {
                    id: heading
                    anchors.verticalCenter: name.verticalCenter
                    text: qsTr("In the mix")
                }
                MixName {
                    id: name
                    anchors {
                        left: heading.right
                        leftMargin: 6
                        right: pin.left
                        rightMargin: 6
                        bottom: parent.bottom
                        bottomMargin: 2
                    }
                    height: 22
                    visible: panel.mix !== null && panel.mix.pinned
                    mix: panel.mix
                }
                IconButton {
                    id: pin
                    anchors {
                        right: parent.right
                        rightMargin: 6
                        verticalCenter: name.verticalCenter
                    }
                    width: 22
                    height: 22
                    visible: panel.mix !== null
                    checked: panel.mix !== null && panel.mix.pinned
                    glyph: Icons.pin
                    filled: checked
                    iconSize: 12
                    color: checked ? Theme.accent : Theme.section
                    text: checked ? qsTr("Unpin") : qsTr("Pin")
                    onClicked: Viewer.pinMix(panel.mix.mix, !panel.mix.pinned)
                }
            }
            Column {
                width: parent.width
                spacing: 2

                Repeater {
                    model: Viewer.sources
                    delegate: MemberRow { width: content.width }
                }
            }
            Heading {
                visible: panel.others.length > 0
                topPadding: 14
                bottomPadding: 6
                text: qsTr("Recent")
            }
            Column {
                width: parent.width
                spacing: 2

                Repeater {
                    id: recents

                    // Before a row goes, as the button that did it goes too.
                    function focusNear(place) {
                        const next = place + 1 < count ? place : place - 1
                        Qt.callLater(() => {
                            if (next >= 0)
                                itemAt(next).forget.forceActiveFocus(Qt.TabFocusReason)
                            else
                                field.start()
                        })
                    }

                    model: panel.others
                    delegate: RecentRow { width: content.width }
                }
            }
        }
    }
    ScrollArea {
        id: scroll
        anchors.fill: view
        z: -1
        position: view.contentY
        maximum: Math.max(0, view.contentHeight - view.height)
        onMoved: (position) => view.contentY = position
    }
    ScrollBar {
        anchors {
            top: view.top
            right: view.right
            bottom: view.bottom
        }
        position: scroll.position
        maximum: scroll.maximum
        view: view.height
        onMoved: (position) => scroll.scrollTo(position, false)
    }
    Rectangle {
        anchors.right: parent.right
        width: 1
        height: parent.height
        color: Theme.borderSubtle
    }

    component Heading: Text {
        leftPadding: 6
        color: Theme.section
        font.pixelSize: 11
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.8
    }

    // What the rows of both lists are made of.
    component Badge: Rectangle {
        property alias glyph: icon.glyph
        property alias iconColor: icon.color
        property alias iconOpacity: icon.opacity

        x: 24
        width: 28
        height: 28
        radius: 7
        color: "#0fffffff"

        Icon {
            id: icon
            anchors.centerIn: parent
            size: 14
            color: Theme.state
        }
    }
    component Title: Text {
        textFormat: Text.PlainText
        color: Theme.text
        font.pixelSize: 12
        font.weight: Font.DemiBold
        elide: Text.ElideRight
    }
    component Detail: Text {
        textFormat: Text.PlainText
        color: Theme.recentPath
        font.pixelSize: 11
        elide: Text.ElideRight
    }

    component MemberRow: Rectangle {
        id: member

        required property var modelData
        required property int index
        readonly property bool failed: modelData.problem !== ""

        height: Math.max(44, text.height + 12)
        radius: 7
        color: hover.hovered ? "#0affffff" : "transparent"
        Accessible.role: Accessible.ListItem
        Accessible.name: modelData.title

        HoverHandler { id: hover }

        Text {
            anchors {
                right: badge.left
                rightMargin: 8
                verticalCenter: parent.verticalCenter
            }
            // The only source has no place in an order.
            visible: Viewer.sources.length > 1
            text: member.index + 1
            color: Theme.accent
            font.pixelSize: 11
            font.weight: Font.DemiBold
        }
        Badge {
            id: badge
            anchors.verticalCenter: parent.verticalCenter
            glyph: member.modelData.web ? Icons.web : Icons.folderOpen
        }
        Column {
            id: text
            anchors {
                left: badge.right
                leftMargin: 9
                right: remove.visible ? remove.left : parent.right
                rightMargin: 9
                verticalCenter: parent.verticalCenter
            }
            spacing: 2

            Title {
                width: parent.width
                text: member.modelData.title
            }
            Detail {
                width: parent.width
                visible: !member.failed
                text: member.modelData.origin !== "" ? member.modelData.origin
                    : member.modelData.count === 1 ? qsTr("1 item") : qsTr("%1 items").arg(member.modelData.count)
            }
            // In full, as it is the only place that says so.
            Detail {
                width: parent.width
                visible: member.failed
                text: member.modelData.problem
                color: Theme.alert
                wrapMode: Text.Wrap
            }
            T.AbstractButton {
                id: signIn
                visible: member.modelData.needsSignIn
                enabled: !Viewer.loading
                implicitWidth: contentItem.implicitWidth
                implicitHeight: contentItem.implicitHeight
                focusPolicy: Qt.TabFocus
                text: qsTr("Sign in")
                Accessible.name: qsTr("Sign in to open %1").arg(member.modelData.title)
                onClicked: Ui.signInWanted()
                Keys.onReturnPressed: click()
                Keys.onEnterPressed: click()

                HoverHandler { cursorShape: Qt.PointingHandCursor }
                FocusRing { visible: signIn.visualFocus; radius: 3; gap: 1 }
                contentItem: Text {
                    text: signIn.text
                    color: Theme.accent
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                    font.underline: true
                }
            }
        }
        IconButton {
            id: remove
            anchors {
                right: parent.right
                rightMargin: 5
                verticalCenter: parent.verticalCenter
            }
            visible: Viewer.sources.length > 1
            enabled: !Viewer.loading
            width: 24
            height: 24
            glyph: Icons.close
            iconSize: 14
            color: Theme.section
            text: qsTr("Remove from the mix")
            Accessible.name: qsTr("Remove %1 from the mix").arg(member.modelData.title)
            onVisualFocusChanged: if (visualFocus) view.reveal(member)
            onClicked: Viewer.removeSource(member.index)
        }
    }

    // The whole row adds the source or opens the mix. The button to remove it
    // from the list lies over the icon, far from that.
    component RecentRow: Item {
        id: recent

        required property var modelData
        required property int index
        readonly property var entry: modelData.entry
        readonly property bool isMix: entry.mix !== ""
        readonly property bool renaming: isMix && Ui.renamingMix === entry.mix
        property alias forget: forget

        onRenamingChanged: Qt.callLater(() => Ui.focusRenamed(recent.entry, row))
        Component.onCompleted: Ui.focusRenamed(entry, row)

        height: 44

        HoverHandler { id: hover }

        T.AbstractButton {
            id: row
            anchors.fill: parent
            enabled: !Viewer.loading && !recent.renaming
            opacity: Viewer.loading ? 0.55 : 1
            hoverEnabled: true
            focusPolicy: Qt.TabFocus
            text: recent.entry.title
            Accessible.name: (recent.isMix ? qsTr("Open %1") : qsTr("Add %1")).arg(text)
            Accessible.description: recent.entry.detail
            onVisualFocusChanged: if (visualFocus) view.reveal(recent)
            onClicked: {
                if (scroll.caught || menu.held)
                    return
                if (recent.isMix)
                    Viewer.openRecent(recent.modelData.index)
                else
                    Viewer.addRecent(recent.modelData.index)
            }
            Keys.onReturnPressed: click()
            Keys.onEnterPressed: click()
            Keys.onPressed: (event) => event.accepted = recent.isMix && Ui.pressMixKey(event, recent.entry, row)

            HoverHandler { cursorShape: Qt.PointingHandCursor }
            MenuGesture {
                id: menu
                enabled: recent.isMix
                onWanted: (position, spot) => Ui.mixMenuWanted(recent.entry, spot)
            }

            background: Rectangle {
                radius: 7
                color: row.hovered ? "#0affffff" : "transparent"
                border.width: row.visualFocus ? 2 : 0
                border.color: Theme.accent
            }
        }
        Badge {
            id: badge
            anchors.verticalCenter: parent.verticalCenter
            color: "#0affffff"
            glyph: recent.isMix ? Icons.layers : recent.entry.web ? Icons.web : Icons.folderOpen
            iconColor: row.hovered ? Theme.state : Theme.section
            iconOpacity: forget.shown ? 0 : 1
        }
        Column {
            anchors {
                left: badge.right
                leftMargin: 9
                right: action.left
                rightMargin: 9
                verticalCenter: parent.verticalCenter
            }
            spacing: 2

            Row {
                width: parent.width
                spacing: 5
                visible: !recent.renaming

                Title {
                    width: Math.min(implicitWidth, parent.width - (pinned.visible ? pinned.width + 5 : 0))
                    text: recent.entry.title
                    color: row.hovered ? Theme.text : Theme.muted
                    font.weight: Font.Medium
                }
                Icon {
                    id: pinned
                    anchors.verticalCenter: parent.verticalCenter
                    visible: recent.entry.pinned
                    glyph: Icons.pin
                    size: 10
                    color: Theme.accent
                }
            }
            Loader {
                width: parent.width
                active: recent.renaming
                visible: active
                sourceComponent: MixNameField { mix: recent.entry }
            }
            Detail {
                width: parent.width
                text: recent.entry.web ? recent.entry.location.replace(/^https?:\/\//, "").replace(/\/$/, "")
                                       : recent.entry.detail
                // The end of a path says the most.
                elide: recent.isMix ? Text.ElideRight : Text.ElideMiddle
            }
        }
        Rectangle {
            id: action
            anchors {
                right: parent.right
                rightMargin: 5
                verticalCenter: parent.verticalCenter
            }
            visible: !recent.renaming
            width: recent.isMix ? open.implicitWidth + 16 : 24
            height: 24
            radius: 6
            color: recent.isMix ? (row.hovered ? "#1cffffff" : "#0fffffff") : (row.hovered ? "#338cd7ff" : "#1a8cd7ff")

            Icon {
                anchors.centerIn: parent
                visible: !recent.isMix
                glyph: Icons.plus
                size: 14
                color: Theme.accent
            }
            Text {
                id: open
                anchors.centerIn: parent
                visible: recent.isMix
                text: qsTr("Open")
                color: row.hovered ? Theme.text : Theme.muted
                font.pixelSize: 11
                font.weight: Font.DemiBold
            }
        }
        IconButton {
            id: forget

            readonly property bool shown: hover.hovered || visualFocus || row.visualFocus

            anchors.fill: badge
            radius: 7
            opacity: !shown ? 0 : hovered || visualFocus ? 1 : 0.7
            glyph: Icons.close
            iconSize: 13
            text: qsTr("Remove from recents")
            Accessible.name: qsTr("Remove %1 from recents").arg(recent.entry.title)
            onVisualFocusChanged: if (visualFocus) view.reveal(recent)
            onClicked: {
                recents.focusNear(recent.index)
                Viewer.forgetRecent(recent.modelData.index)
            }
        }
    }
}
