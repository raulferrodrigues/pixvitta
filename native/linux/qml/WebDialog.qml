import QtQuick
import Pixvitta

// Opens an address while a collection is open. It stays until that worked.
Dialog {
    id: dialog

    title: qsTr("Open from the web")
    onAboutToShow: {
        Viewer.dismissError()
        form.start()
    }

    WebForm {
        id: form
        width: parent.width
    }
    Text {
        width: parent.width
        visible: Viewer.error !== ""
        text: Viewer.error
        textFormat: Text.PlainText
        color: "#fca5a5"
        font.pixelSize: 14
        wrapMode: Text.Wrap
    }

    Connections {
        target: Viewer
        function onCollectionChanged() { dialog.close() }
    }
}
