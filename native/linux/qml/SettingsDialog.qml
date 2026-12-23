import QtQuick
import QtQuick.Templates as T
import Pixvitta

// The settings, and the keyboard shortcuts as a second page of the same
// dialog.
T.Popup {
    id: dialog

    property string page: "settings"
    readonly property bool shortcuts: page === "shortcuts"
    readonly property FocusMemory memory: FocusMemory { target: dialog }

    // Keeps the page at its end while it is still being laid out.
    property bool atEnd: false

    // `wanted` is a page, or "updates" for where those are on the first one.
    function show(wanted) {
        page = wanted === "updates" ? "settings" : wanted
        open()
        atEnd = wanted === "updates"
        if (atEnd)
            scroll.scrollTo(scroll.maximum, false)
    }

    parent: T.Overlay.overlay
    // Not anchored, as that doesn't follow the scale.
    x: Math.round((parent.width - width * scale) / 2)
    y: Math.round((parent.height - height * scale) / 2)
    scale: Ui.scale
    transformOrigin: T.Popup.TopLeft
    width: Math.min(720, parent.width / scale - 32)
    height: Math.min(implicitHeight, Math.min(900, parent.height / scale * 0.88))
    implicitHeight: header.height + body.contentHeight + 1
    modal: true
    focus: true
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
    onPageChanged: body.contentY = 0
    onAboutToShow: body.contentY = 0
    onOpened: atEnd = false

    T.Overlay.modal: Rectangle {
        color: "#a6000000"
        Behavior on opacity { NumberAnimation { duration: Ui.duration(120) } }
    }
    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Ui.duration(120) }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Ui.duration(90) }
    }
    background: Rectangle {
        radius: 16
        color: Theme.background
        border.color: Theme.border
    }

    contentItem: FocusScope {
        id: content

        readonly property Item focused: Window.activeFocusItem

        // Brings the control with the keyboard's focus into view.
        function reveal() {
            let page = focused
            while (page && page !== pages)
                page = page.parent
            if (!page)
                return
            const top = focused.mapToItem(pages, 0, 0).y + body.margin
            const room = 48
            if (top - room < body.contentY)
                scroll.scrollTo(top - room, true)
            else if (top + focused.height + room > body.contentY + body.height)
                scroll.scrollTo(top + focused.height + room - body.height, true)
        }

        focus: true
        onFocusedChanged: reveal()
        Keys.onPressed: (event) => {
            const page = body.height * 0.85
            if (event.key === Qt.Key_Down)
                scroll.scrollBy(60, true)
            else if (event.key === Qt.Key_Up)
                scroll.scrollBy(-60, true)
            else if (event.key === Qt.Key_PageDown)
                scroll.scrollBy(page, true)
            else if (event.key === Qt.Key_PageUp)
                scroll.scrollBy(-page, true)
            else if (event.text === "?" && dialog.shortcuts)
                dialog.close()
            else if (event.text === "?")
                dialog.page = "shortcuts"
            else
                return
            event.accepted = true
        }

        Item {
            id: header
            width: parent.width
            height: 59

            Row {
                anchors {
                    left: parent.left
                    leftMargin: 16
                    verticalCenter: parent.verticalCenter
                }
                spacing: 8

                HeaderButton {
                    visible: dialog.shortcuts
                    glyph: Icons.back
                    text: qsTr("Back to settings")
                    onClicked: dialog.page = "settings"
                }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: dialog.shortcuts ? qsTr("Keyboard shortcuts") : qsTr("Settings")
                    color: Theme.heading
                    font.pixelSize: 16
                    font.weight: Font.DemiBold
                }
            }
            Row {
                anchors {
                    right: parent.right
                    rightMargin: 16
                    verticalCenter: parent.verticalCenter
                }
                spacing: 8

                PrimaryButton {
                    visible: !dialog.shortcuts
                    implicitHeight: 34
                    horizontalPadding: 12
                    font.pixelSize: 14
                    font.weight: Font.Normal
                    fill: Theme.controlMuted
                    outline: Theme.border
                    color: Theme.muted
                    glyph: Icons.keyboard
                    iconSize: 16
                    text: qsTr("Keyboard shortcuts")
                    onClicked: dialog.page = "shortcuts"
                }
                HeaderButton {
                    glyph: Icons.close
                    text: qsTr("Close")
                    onClicked: dialog.close()
                }
            }
            Rectangle {
                anchors.bottom: parent.bottom
                x: 1
                width: parent.width - 2
                height: 1
                color: Theme.borderSubtle
            }
        }

        ScrollArea {
            id: scroll
            anchors.fill: body
            position: body.contentY
            maximum: Math.max(0, body.contentHeight - body.height)
            onMoved: (position) => body.contentY = position
            onMaximumChanged: if (dialog.atEnd) scrollTo(maximum, false)
        }
        Flickable {
            id: body

            readonly property real margin: 20

            anchors {
                top: header.bottom
                left: parent.left
                right: parent.right
                bottom: parent.bottom
                bottomMargin: 1
            }
            contentHeight: pages.height + 2 * margin
            // A row grows with what it has to say.
            onContentHeightChanged: content.reveal()
            interactive: false
            clip: true

            Loader {
                id: pages
                x: body.margin
                y: body.margin
                width: body.width - 2 * body.margin - 4
                sourceComponent: dialog.shortcuts ? shortcutsPage : settingsPage
            }
        }
        ScrollBar {
            anchors {
                top: body.top
                right: body.right
                bottom: body.bottom
                bottomMargin: 8
            }
            position: scroll.position
            maximum: scroll.maximum
            view: body.height
            onMoved: (position) => scroll.scrollTo(position, false)
        }
    }

    Component {
        id: shortcutsPage
        ShortcutsList {}
    }

    Component {
        id: settingsPage

        Column {
            spacing: 24

            Section {
                title: qsTr("Viewer")

                SelectRow {
                    title: qsTr("Layout")
                    description: qsTr("Choose how controls are arranged around the media. Each folder remembers its own.")
                    options: Options.layouts
                    value: Viewer.settings.layout
                    onChosen: (value) => Viewer.settings.layout = value
                }
                SwitchRow {
                    title: qsTr("Unobtrusive controls")
                    description: qsTr("Fade the controls until the pointer comes near them.")
                    checked: Viewer.settings.autoHideControls
                    onToggled: (checked) => Viewer.settings.autoHideControls = checked
                }
                SwitchRow {
                    last: true
                    title: qsTr("Glow effects")
                    description: qsTr("Add a soft accent glow to highlights and the start screen.")
                    checked: Viewer.settings.glowEffects
                    onToggled: (checked) => Viewer.settings.glowEffects = checked
                }
            }
            Section {
                title: qsTr("Playback")

                SwitchRow {
                    title: qsTr("Autoplay videos")
                    description: qsTr("Start playback when a video becomes current.")
                    checked: Viewer.settings.videoAutoplay
                    onToggled: (checked) => Viewer.settings.videoAutoplay = checked
                }
                SwitchRow {
                    title: qsTr("Loop videos by default")
                    description: qsTr("Start video media with looping enabled.")
                    checked: Viewer.settings.videoLoop
                    onToggled: (checked) => Viewer.settings.videoLoop = checked
                }
                SwitchRow {
                    title: qsTr("Show video controls")
                    description: qsTr("Show playback controls over videos when the pointer moves.")
                    checked: Viewer.settings.videoControls
                    onToggled: (checked) => Viewer.settings.videoControls = checked
                }
                SelectRow {
                    last: true
                    title: qsTr("Media size")
                    description: qsTr("Controls how images, GIFs, and videos fit the viewer. Each folder remembers its own.")
                    options: Options.mediaSizes
                    value: Viewer.settings.mediaSize
                    onChosen: (value) => Viewer.settings.mediaSize = value
                }
            }
            Section {
                title: qsTr("Navigation")

                SelectRow {
                    title: qsTr("File order")
                    description: qsTr("Choose how files are sorted in the viewer. Each folder remembers its own.")
                    options: Options.fileOrders
                    value: Viewer.settings.fileOrder
                    onChosen: (value) => Viewer.settings.fileOrder = value
                }
                SwitchRow {
                    title: qsTr("Reverse file order")
                    description: qsTr("Show files in the opposite order. Each folder remembers its own.")
                    checked: Viewer.settings.reverseFileOrder
                    onToggled: (checked) => Viewer.settings.reverseFileOrder = checked
                }
                SwitchRow {
                    title: qsTr("Wrap at folder ends")
                    description: qsTr("Continue from last to first, and first to last.")
                    checked: Viewer.settings.wrapNavigation
                    onToggled: (checked) => Viewer.settings.wrapNavigation = checked
                }
                SwitchRow {
                    last: true
                    title: qsTr("Include hidden files")
                    description: qsTr("Show supported dotfiles in the current folder.")
                    checked: Viewer.settings.includeHidden
                    onToggled: (checked) => Viewer.settings.includeHidden = checked
                }
            }
            Section {
                title: qsTr("Accounts")

                SettingRow {
                    last: true
                    title: Viewer.signedIn ? qsTr("ExHentai · Signed in") : qsTr("ExHentai")
                    description: qsTr("Opens ExHentai galleries with your E-Hentai forums account.")

                    PrimaryButton {
                        implicitHeight: 34
                        horizontalPadding: 12
                        font.pixelSize: 14
                        text: Viewer.signedIn ? qsTr("Sign out") : qsTr("Sign in")
                        onClicked: Viewer.signedIn ? Viewer.signOut() : Ui.signInWanted()
                    }
                }
            }
            Section {
                title: qsTr("Updates")

                SettingRow {
                    last: true
                    title: qsTr("Version %1").arg(Build.version)
                    description: {
                        if (Updates.problem)
                            return (Updates.state === Updates.Available ? qsTr("Couldn't install version %1: %2").arg(Updates.version)
                                                                        : qsTr("Couldn't check for updates: %1")).arg(Updates.problem)
                        switch (Updates.state) {
                        case Updates.NotPackaged: return qsTr("Updates are only available in packaged builds.")
                        case Updates.NoInstaller: return qsTr("Updates come with the rest of the system's.")
                        case Updates.Checking: return qsTr("Checking for updates...")
                        case Updates.UpToDate: return qsTr("You're up to date.")
                        case Updates.Available: return qsTr("Version %1 is available.").arg(Updates.version)
                        case Updates.Installing: return qsTr("Installing version %1 (%2%)").arg(Updates.version).arg(Updates.percent)
                        case Updates.Installed: return qsTr("Version %1 is installed. Restart to use it.").arg(Updates.version)
                        default: return Build.nightly ? qsTr("Following Nightly releases.") : qsTr("Following stable releases.")
                        }
                    }
                    failed: Updates.problem !== ""
                    progress: Updates.state === Updates.Installing ? Updates.percent / 100 : -1

                    PrimaryButton {
                        implicitHeight: 34
                        horizontalPadding: 12
                        font.pixelSize: 14
                        outline: Updates.pending ? Theme.accent : Theme.controlBorder
                        enabled: Updates.state !== Updates.NotPackaged && Updates.state !== Updates.NoInstaller
                        // Stays enabled while it waits, to keep the keyboard's focus.
                        opacity: enabled && Updates.state !== Updates.Checking && Updates.state !== Updates.Installing ? 1 : 0.45
                        text: {
                            switch (Updates.state) {
                            case Updates.Checking: return qsTr("Checking...")
                            case Updates.Available: return qsTr("Install")
                            case Updates.Installing: return qsTr("Installing...")
                            case Updates.Installed: return qsTr("Restart to update")
                            default: return qsTr("Check for updates")
                            }
                        }
                        onClicked: {
                            if (Updates.state === Updates.Available)
                                Updates.install()
                            else if (Updates.state === Updates.Installed)
                                Updates.restart()
                            else
                                Updates.check()
                        }
                    }
                }
            }
        }
    }

    component HeaderButton: IconButton {
        width: 34
        height: 34
        radius: 8
        fill: Theme.controlMuted
        outline: Theme.border
    }

    component Section: Column {
        id: section

        property string title
        default property alias rows: list.data

        width: parent ? parent.width : 0
        spacing: 8

        Text {
            leftPadding: 4
            text: section.title
            color: Theme.section
            font.pixelSize: 11
            font.weight: Font.DemiBold
            font.capitalization: Font.AllUppercase
            font.letterSpacing: 0.9
        }
        Rectangle {
            width: parent.width
            height: list.height
            radius: 12
            color: "#6620272b"
            border.color: Theme.border

            Column {
                id: list
                width: parent.width
            }
        }
    }

    // A setting: what it is on the left, its control on the right.
    component SettingRow: Item {
        id: row

        property string title
        property string description
        property bool last: false
        // The description says what went wrong.
        property bool failed: false
        // How much is done, from 0 to 1. Less shows no bar.
        property real progress: -1
        default property alias control: holder.data

        width: parent ? parent.width : 0
        height: Math.max(56, texts.height + 20)

        Column {
            id: texts
            anchors {
                left: parent.left
                leftMargin: 16
                right: holder.left
                rightMargin: 16
                verticalCenter: parent.verticalCenter
            }
            spacing: 2

            Text {
                width: parent.width
                text: row.title
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
                wrapMode: Text.Wrap
            }
            Text {
                width: parent.width
                text: row.description
                textFormat: Text.PlainText
                color: row.failed ? Theme.text : Theme.muted
                font.pixelSize: 12
                wrapMode: Text.Wrap
            }
            Rectangle {
                visible: row.progress >= 0
                width: parent.width
                height: 4
                radius: 2
                color: Theme.controlMuted

                Rectangle {
                    width: parent.width * row.progress
                    height: parent.height
                    radius: 2
                    color: Theme.accent
                }
            }
        }
        Item {
            id: holder
            anchors {
                right: parent.right
                rightMargin: 16
                verticalCenter: parent.verticalCenter
            }
            width: childrenRect.width
            height: childrenRect.height
        }
        Rectangle {
            anchors.bottom: parent.bottom
            visible: !row.last
            x: 1
            width: parent.width - 2
            height: 1
            color: Theme.borderSubtle
        }
    }

    component SwitchRow: SettingRow {
        id: switchRow

        property bool checked: false
        signal toggled(bool checked)

        Switch {
            // Follows the setting rather than its own click.
            checked: switchRow.checked
            Accessible.name: switchRow.title
            onToggled: {
                switchRow.toggled(checked)
                checked = Qt.binding(() => switchRow.checked)
            }
        }
    }

    component SelectRow: SettingRow {
        id: selectRow

        property var options
        property int value
        signal chosen(int value)

        Select {
            model: selectRow.options
            selected: selectRow.value
            Accessible.name: selectRow.title
            onChosen: (value) => selectRow.chosen(value)
        }
    }
}
