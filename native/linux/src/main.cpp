#include "viewer.h"

#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QStandardPaths>

#include <clocale>
#include <malloc.h>

int main(int argc, char *argv[])
{
    // Gives the memory of decoded pictures back to the system when they are
    // freed. By default glibc keeps ever larger blocks for reuse, in each of
    // the threads that decode, which adds up to hundreds of MB.
    mallopt(M_MMAP_THRESHOLD, 1024 * 1024);

    // libmpv's render API draws with OpenGL, so the scene graph has to as well.
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);

    QGuiApplication app(argc, argv);
    // Names the settings and cache folders. The Electron app has its own
    // under "pixvitta" while both exist.
    QGuiApplication::setApplicationName(QStringLiteral("pixvitta-native"));
    QGuiApplication::setApplicationDisplayName(QStringLiteral("Pixvitta"));
    QGuiApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Pixvitta/icon.png")));
    // QGuiApplication applies the user's locale; libmpv refuses to start
    // unless numbers are formatted the C way.
    std::setlocale(LC_NUMERIC, "C");

    // Qt has removed its own options by now.
    if (argc > 2) {
        qCritical("Usage: pixvitta [folder, file or address]");
        return 2;
    }

    const QString cache = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    Viewer viewer(QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation),
                  cache + QStringLiteral("/thumbnails"), cache + QStringLiteral("/web"));
    // The path as given: it need not be valid text.
    if (argc == 2)
        viewer.open(argv[1]);

    QQmlApplicationEngine engine;
    engine.addImportPath(QStringLiteral("qrc:/qt/qml"));
    engine.load(QUrl(QStringLiteral("qrc:/qt/qml/Pixvitta/qml/Main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;

    return QGuiApplication::exec();
}
