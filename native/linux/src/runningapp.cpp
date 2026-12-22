#include "runningapp.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDir>
#include <QFile>

namespace {

const QString service = QStringLiteral("com.raulrodrigues.pixvitta.next");
const QString path = QStringLiteral("/com/raulrodrigues/pixvitta/next");
const QString interface = QStringLiteral("org.freedesktop.Application");
const QString tokenKey = QStringLiteral("activation-token");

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

// Takes the token to where Qt looks for it when a window asks for the focus.
void useToken(const QVariantMap &platformData)
{
    const QByteArray token = platformData.value(tokenKey).toString().toUtf8();
    if (!token.isEmpty())
        qputenv("XDG_ACTIVATION_TOKEN", token);
}

} // namespace

QList<QByteArray> locationsIn(const QList<QByteArray> &arguments)
{
    QList<QByteArray> locations;
    for (const QByteArray &argument : arguments) {
        if (argument.isEmpty() || argument.startsWith('-'))
            continue;
        if (argument.startsWith(fileScheme))
            locations.append(QByteArray::fromPercentEncoding(argument.mid(fileScheme.size())));
        else if (isUri(argument) || argument.startsWith('/'))
            locations.append(argument);
        else
            locations.append(QFile::encodeName(QDir::currentPath()) + '/' + argument);
    }
    return locations;
}

RunningApp::RunningApp(QObject *parent) : QObject(parent) {}

bool RunningApp::handOver(const QList<QByteArray> &locations, const QByteArray &activationToken)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    // The object comes first, so it is there for whoever finds the name.
    bus.registerObject(path, this, QDBusConnection::ExportAllSlots);
    if (!bus.isConnected() || bus.registerService(service))
        return false;

    QVariantMap platformData;
    if (!activationToken.isEmpty())
        platformData.insert(tokenKey, QString::fromUtf8(activationToken));
    QDBusMessage call = QDBusMessage::createMethodCall(
        service, path, interface, locations.isEmpty() ? QStringLiteral("Activate") : QStringLiteral("Open"));
    if (!locations.isEmpty()) {
        QStringList uris;
        for (const QByteArray &location : locations)
            uris.append(toUri(location));
        call << uris;
    }
    call << platformData;
    return bus.call(call, QDBus::Block, answerMs).type() == QDBusMessage::ReplyMessage;
}

void RunningApp::Activate(const QVariantMap &platformData)
{
    useToken(platformData);
    emit asked({});
}

void RunningApp::Open(const QStringList &uris, const QVariantMap &platformData)
{
    useToken(platformData);
    QList<QByteArray> arguments;
    for (const QString &uri : uris)
        arguments.append(uri.toUtf8());
    emit asked(locationsIn(arguments));
}
