#include "keyring.h"

#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDBusObjectPath>
#include <QDBusReply>
#include <QDBusVariant>
#include <QEventLoop>
#include <QMap>
#include <QTimer>

// The Secret Service API of the desktop's keyring:
// https://specifications.freedesktop.org/secret-service-spec/latest/
// On KDE the browsers use KWallet's own API instead, so nothing is found.

namespace {

using Paths = QList<QDBusObjectPath>;

const auto service = QStringLiteral("org.freedesktop.secrets");
const auto servicePath = QStringLiteral("/org/freedesktop/secrets");

QDBusMessage call(const QString &method, const QVariantList &arguments)
{
    auto message = QDBusMessage::createMethodCall(service, servicePath,
                                                  QStringLiteral("org.freedesktop.Secret.Service"), method);
    message.setArguments(arguments);
    return QDBusConnection::sessionBus().call(message);
}

// Shows the keyring's own dialog, and waits until it is gone.
void prompt(const QDBusObjectPath &path, const std::function<bool()> &cancelled)
{
    QDBusInterface dialog(service, path.path(), QStringLiteral("org.freedesktop.Secret.Prompt"));
    QEventLoop loop;
    // Not `Completed`'s arguments: what is still locked shows afterwards.
    dialog.connection().connect(service, path.path(), dialog.interface(), QStringLiteral("Completed"), &loop,
                                SLOT(quit()));
    QTimer::singleShot(120'000, &loop, [&] { loop.exit(1); });
    QTimer timer;
    QObject::connect(&timer, &QTimer::timeout, &loop, [&] {
        if (cancelled())
            loop.exit(1);
    });
    timer.start(100);
    if (dialog.call(QStringLiteral("Prompt"), QString()).type() != QDBusMessage::ReplyMessage)
        return;
    if (loop.exec() != 0)
        dialog.call(QStringLiteral("Dismiss"));
}

} // namespace

QList<QByteArray> browserPasswords(const std::function<bool()> &cancelled)
{
    qDBusRegisterMetaType<QMap<QString, QString>>();
    const QMap<QString, QString> wanted{
        {QStringLiteral("xdg:schema"), QStringLiteral("chrome_libsecret_os_crypt_password_v2")}};
    const auto search = [&](qsizetype list) {
        const QDBusMessage reply = call(QStringLiteral("SearchItems"), {QVariant::fromValue(wanted)});
        return qdbus_cast<Paths>(reply.arguments().value(list));
    };
    const Paths locked = search(1);
    if (!locked.isEmpty()) {
        const QDBusMessage reply = call(QStringLiteral("Unlock"), {QVariant::fromValue(locked)});
        const auto path = reply.arguments().value(1).value<QDBusObjectPath>();
        if (path.path().size() > 1 && !cancelled())
            prompt(path, cancelled);
    }
    if (cancelled())
        return {};
    const Paths items = search(0);
    // "plain": they are not encrypted on their way, which is over the user's
    // own bus.
    const QDBusMessage session = call(QStringLiteral("OpenSession"),
                                      {QStringLiteral("plain"), QVariant::fromValue(QDBusVariant(QString()))});
    const QVariant id = session.arguments().value(1);
    if (items.isEmpty() || !id.isValid())
        return {};
    const QDBusMessage reply = call(QStringLiteral("GetSecrets"), {QVariant::fromValue(items), id});
    if (reply.type() != QDBusMessage::ReplyMessage)
        return {};

    // By item: the session, parameters of the encryption, the secret and its
    // type.
    QList<QByteArray> passwords;
    const auto secrets = reply.arguments().value(0).value<QDBusArgument>();
    secrets.beginMap();
    while (!secrets.atEnd()) {
        QDBusObjectPath item, owner;
        QByteArray parameters, secret;
        QString type;
        secrets.beginMapEntry();
        secrets >> item;
        secrets.beginStructure();
        secrets >> owner >> parameters >> secret >> type;
        secrets.endStructure();
        secrets.endMapEntry();
        passwords.append(secret);
    }
    secrets.endMap();
    return passwords;
}
