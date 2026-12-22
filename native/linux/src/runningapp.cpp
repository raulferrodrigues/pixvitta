#include "runningapp.h"

#include "buildinfo.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QGuiApplication>
#include <QWindow>

#include <xcb/xcb.h>

#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <memory>

namespace {

const QString service = QStringLiteral(PIXVITTA_BUS_NAME);
// The specification makes it from the name.
const QString path = QLatin1Char('/') + QString(service).replace(QLatin1Char('.'), QLatin1Char('/'));
const QString interface = QStringLiteral("org.freedesktop.Application");
const QString tokenKey = QStringLiteral("activation-token");
const QString startupIdKey = QStringLiteral("desktop-startup-id");

// An app that doesn't answer for this long hangs, and a new one starts.
constexpr int answerMs = 5000;

const QByteArray fileScheme = QByteArrayLiteral("file://");

bool isUri(const QByteArray &location)
{
    return location.contains("://");
}

QString toUri(const QByteArray &location)
{
    return QString::fromLatin1(isUri(location) ? location : fileScheme + location.toPercentEncoding("/"));
}

Launch launchFrom(const QVariantMap &platformData)
{
    return {platformData.value(tokenKey).toString().toUtf8(), platformData.value(startupIdKey).toString().toUtf8()};
}

struct Free
{
    void operator()(void *reply) const { std::free(reply); }
};

xcb_atom_t atom(xcb_connection_t *connection, const char *name)
{
    const auto cookie = xcb_intern_atom(connection, false, uint16_t(std::strlen(name)), name);
    const std::unique_ptr<xcb_intern_atom_reply_t, Free> reply(xcb_intern_atom_reply(connection, cookie, nullptr));
    return reply ? reply->atom : XCB_ATOM_NONE;
}

// Gives the window the focus as of a time. Qt would say when the user last did
// something in this app, which is before what they did elsewhere since, and
// the window would stay behind.
void activate(xcb_connection_t *connection, xcb_window_t root, xcb_window_t window, uint32_t time)
{
    xcb_client_message_event_t message = {};
    message.response_type = XCB_CLIENT_MESSAGE;
    message.format = 32;
    message.window = window;
    message.type = atom(connection, "_NET_ACTIVE_WINDOW");
    message.data.data32[0] = 1; // from an app
    message.data.data32[1] = time;
    xcb_send_event(connection, false, root, XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT,
                   reinterpret_cast<const char *>(&message));
}

// Tells the desktop that the launch is done, or it shows a busy pointer until
// it gives up
// (https://specifications.freedesktop.org/startup-notification-spec/latest/).
void endStartup(xcb_connection_t *connection, xcb_window_t root, xcb_window_t window, const QByteArray &startupId)
{
    const QByteArray text = "remove: ID=" + startupId;
    xcb_client_message_event_t message = {};
    message.response_type = XCB_CLIENT_MESSAGE;
    message.format = 8;
    message.window = window;
    message.type = atom(connection, "_NET_STARTUP_INFO_BEGIN");
    const xcb_atom_t rest = atom(connection, "_NET_STARTUP_INFO");
    // In parts, with the null at its end.
    constexpr int part = sizeof message.data.data8;
    for (int sent = 0; sent <= text.size(); sent += part) {
        std::memset(message.data.data8, 0, part);
        std::memcpy(message.data.data8, text.constData() + sent, size_t(qMin(qsizetype(part), text.size() - sent)));
        xcb_send_event(connection, false, root, XCB_EVENT_MASK_PROPERTY_CHANGE, reinterpret_cast<const char *>(&message));
        message.type = rest;
    }
}

} // namespace

QList<QByteArray> locationsIn(const QList<QByteArray> &arguments)
{
    // As its bytes, which Qt would turn into text.
    std::error_code none;
    const std::string folder = std::filesystem::current_path(none).string();
    QList<QByteArray> locations;
    for (const QByteArray &argument : arguments) {
        if (argument.isEmpty() || argument.startsWith('-'))
            continue;
        if (argument.startsWith(fileScheme))
            locations.append(QByteArray::fromPercentEncoding(argument.mid(fileScheme.size())));
        else if (isUri(argument) || argument.startsWith('/'))
            locations.append(argument);
        else
            locations.append(QByteArray::fromStdString(folder) + '/' + argument);
    }
    return locations;
}

RunningApp::RunningApp(QObject *parent) : QObject(parent) {}

bool RunningApp::handOver(const QList<QByteArray> &locations, const Launch &launch)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    // The object comes first, so it is there for whoever finds the name.
    bus.registerObject(path, this, QDBusConnection::ExportAllSlots);
    if (!bus.isConnected() || bus.registerService(service))
        return false;

    QVariantMap platformData;
    if (!launch.activationToken.isEmpty())
        platformData.insert(tokenKey, QString::fromUtf8(launch.activationToken));
    if (!launch.startupId.isEmpty())
        platformData.insert(startupIdKey, QString::fromUtf8(launch.startupId));
    QDBusMessage call = QDBusMessage::createMethodCall(
        service, path, interface, locations.isEmpty() ? QStringLiteral("Activate") : QStringLiteral("Open"));
    if (!locations.isEmpty()) {
        QStringList uris;
        for (const QByteArray &location : locations)
            uris.append(toUri(location));
        call << uris;
    }
    call << platformData;
    if (bus.call(call, QDBus::Block, answerMs).type() == QDBusMessage::ReplyMessage)
        return true;
    // It gets the name once the one that hangs is gone.
    bus.interface()->registerService(service, QDBusConnectionInterface::QueueService);
    return false;
}

void RunningApp::Activate(const QVariantMap &platformData)
{
    emit asked({}, launchFrom(platformData));
}

void RunningApp::Open(const QStringList &uris, const QVariantMap &platformData)
{
    QList<QByteArray> arguments;
    for (const QString &uri : uris)
        arguments.append(uri.toUtf8());
    emit asked(locationsIn(arguments), launchFrom(platformData));
}

void bringToFront(QWindow *window, const Launch &launch)
{
    window->setWindowStates(window->windowStates() & ~Qt::WindowMinimized);
    window->raise();

    const auto x11 = qGuiApp->nativeInterface<QNativeInterface::QX11Application>();
    if (!x11) {
        // Where Qt looks for it.
        if (!launch.activationToken.isEmpty())
            qputenv("XDG_ACTIVATION_TOKEN", launch.activationToken);
        window->requestActivate();
        return;
    }
    xcb_connection_t *connection = x11->connection();
    const xcb_window_t root = xcb_setup_roots_iterator(xcb_get_setup(connection)).data->root;
    const xcb_window_t id = xcb_window_t(window->winId());
    const qsizetype at = launch.startupId.lastIndexOf("_TIME");
    const uint32_t time = at < 0 ? 0 : uint32_t(launch.startupId.mid(at + 5).toULongLong());
    if (time > 0)
        activate(connection, root, id, time);
    else
        window->requestActivate();
    if (!launch.startupId.isEmpty())
        endStartup(connection, root, id, launch.startupId);
    xcb_flush(connection);
}
