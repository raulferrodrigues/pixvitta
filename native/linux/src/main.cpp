#include "runningapp.h"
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

    // Qt takes it out of the environment.
    const QByteArray activationToken = qgetenv("XDG_ACTIVATION_TOKEN");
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
    const QList<QByteArray> locations = locationsIn(QList<QByteArray>(argv + 1, argv + argc));
    RunningApp running;
    if (running.handOver(locations, activationToken))
        return 0;

    const QString cache = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    Viewer viewer(QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation),
                  cache + QStringLiteral("/thumbnails"), cache + QStringLiteral("/web"));
    viewer.open(locations);

    QQmlApplicationEngine engine;
    engine.addImportPath(QStringLiteral("qrc:/qt/qml"));
    engine.load(QUrl(QStringLiteral("qrc:/qt/qml/Pixvitta/qml/Main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;

    const auto window = qobject_cast<QWindow *>(engine.rootObjects().constFirst());
    QObject::connect(&running, &RunningApp::asked, window, [&viewer, window](const QList<QByteArray> &asked) {
        viewer.open(asked);
        window->setWindowStates(window->windowStates() & ~Qt::WindowMinimized);
        window->raise();
        window->requestActivate();
    });

    return QGuiApplication::exec();
}
