#include "bench.h"
#include "buildinfo.h"
#include "runningapp.h"
#include "updates.h"
#include "viewer.h"

#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QStandardPaths>

#include <clocale>
#include <filesystem>
#include <malloc.h>
#include <unistd.h>

namespace {

int run(int argc, char *argv[])
{
    // Gives the memory of decoded pictures back to the system when they are
    // freed. By default glibc keeps ever larger blocks for reuse, in each of
    // the threads that decode, which adds up to hundreds of MB.
    mallopt(M_MMAP_THRESHOLD, 1024 * 1024);

    // libmpv's render API draws with OpenGL, so the scene graph has to as well.
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);

    // Qt takes them out of the environment.
    const Launch launch = {qgetenv("XDG_ACTIVATION_TOKEN"), qgetenv("DESKTOP_STARTUP_ID")};
    // Desktops on X11 look for the window's desktop entry by this name first,
    // and a development build's file is called "pixvitta" like the release's.
    static char id[] = PIXVITTA_ID;
    argv[0] = id;
    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(QStringLiteral(PIXVITTA_DATA_NAME));
    QGuiApplication::setApplicationVersion(QStringLiteral(PIXVITTA_VERSION));
    QGuiApplication::setApplicationDisplayName(QStringLiteral(PIXVITTA_PRODUCT_NAME));
    QGuiApplication::setDesktopFileName(QStringLiteral(PIXVITTA_ID));
    QGuiApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Pixvitta/icon.png")));
    // QGuiApplication applies the user's locale; libmpv refuses to start
    // unless numbers are formatted the C way.
    std::setlocale(LC_NUMERIC, "C");

    // Qt has removed its own options by now.
    const QList<QByteArray> locations = locationsIn(QList<QByteArray>(argv + 1, argv + argc));
    RunningApp running;
    // A run on the fake web is an app of its own: one that already runs may be
    // on the real web.
    if (!qEnvironmentVariableIsSet("PIXVITTA_TEST_WEB_PORT") && running.handOver(locations, launch))
        return 0;

    // The core lets one app at a time use the web. A stable, a nightly and a
    // development build share its folder and its lock, or together they would
    // send a site more requests than it allows. The lock is beside their
    // configuration folders, as the cache can be cleared while they run.
    const QString web = QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation)
        + QStringLiteral("/pixvitta-native/web");
    const QString webLock = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
        + QStringLiteral("/pixvitta-native-web.lock");
    // Where the same flavor of the Electron app keeps what it remembers.
    const QString electron = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
        + QStringLiteral("/" PIXVITTA_PRODUCT_NAME);
    Viewer viewer(QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation),
                  QStandardPaths::writableLocation(QStandardPaths::CacheLocation) + QStringLiteral("/thumbnails"), web,
                  webLock, electron);
    Bench::mark("open");
    viewer.open(locations);

    QQmlApplicationEngine engine;
    engine.addImportPath(QStringLiteral("qrc:/qt/qml"));
    engine.load(QUrl(QStringLiteral("qrc:/qt/qml/Pixvitta/qml/Main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;

    const auto window = qobject_cast<QWindow *>(engine.rootObjects().constFirst());
#ifdef PIXVITTA_BENCH
    QObject::connect(qobject_cast<QQuickWindow *>(window), &QQuickWindow::frameSwapped, window,
                     [] { Bench::mark("frame"); }, Qt::DirectConnection);
#endif
    QObject::connect(&running, &RunningApp::asked, window, [&](const QList<QByteArray> &asked, const Launch &by) {
        viewer.open(asked);
        bringToFront(window, by);
    });

    return QGuiApplication::exec();
}

} // namespace

int main(int argc, char *argv[])
{
    // Read now: an update replaces the file.
    std::error_code none;
    const std::string program = std::filesystem::read_symlink("/proc/self/exe", none).string();
    const int code = run(argc, argv);
    // Everything is saved and let go of by now.
    if (code == Updates::restartCode)
        execl(program.c_str(), program.c_str(), nullptr);
    return code;
}
