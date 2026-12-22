#include "updates.h"

#include "buildinfo.h"

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>

using namespace std::chrono_literals;

namespace {

const QString service = QStringLiteral("org.freedesktop.PackageKit");
const QString path = QStringLiteral("/org/freedesktop/PackageKit");
const QString interface = QStringLiteral("org.freedesktop.PackageKit");
const QString transactionInterface = QStringLiteral("org.freedesktop.PackageKit.Transaction");
const QString propertiesInterface = QStringLiteral("org.freedesktop.DBus.Properties");

// PackageKit's enumerations; its filters and flags are bits of them.
constexpr qulonglong filterNone = 1 << 1;
constexpr qulonglong onlyTrusted = 1 << 1;
constexpr uint exitSuccess = 1;

constexpr auto firstLook = 15s;
constexpr auto laterLooks = 4h;

QDBusMessage call(const QString &object, const QString &inInterface, const QString &method, const QVariantList &arguments)
{
    QDBusMessage message = QDBusMessage::createMethodCall(service, object, inInterface, method);
    message.setArguments(arguments);
    return message;
}

} // namespace

Updates::Updates(QObject *parent)
    : QObject(parent)
{
    if (QLatin1String(PIXVITTA_FLAVOR) == QLatin1String("dev")) {
        m_state = NotPackaged;
        return;
    }
    auto *bus = QDBusConnection::systemBus().interface();
    const QStringList services = bus ? bus->activatableServiceNames().value() : QStringList();
    if (!services.contains(service)) {
        m_state = NoInstaller;
        return;
    }
    connect(&m_timer, &QTimer::timeout, this, [this] {
        m_timer.start(laterLooks);
        look();
    });
    m_timer.start(firstLook);
}

void Updates::look()
{
    if (m_then || pending())
        return;
    m_found.clear();
    run(QStringLiteral("GetUpdates"), {filterNone}, [this](bool succeeded) {
        if (succeeded && !m_found.isEmpty())
            set(Available);
        else if (m_state == Checking)
            set(succeeded ? UpToDate : Idle, m_error);
    });
}

void Updates::check()
{
    if (m_state != Idle && m_state != UpToDate)
        return;
    set(Checking);
    // A look that runs already answers this one too, if from older lists.
    if (m_then)
        return;
    run(QStringLiteral("RefreshCache"), {false}, [this](bool succeeded) {
        if (succeeded)
            look();
        else
            set(Idle, m_error);
    });
}

void Updates::install()
{
    if (m_state != Available || m_then)
        return;
    m_percent = 0;
    set(Installing);
    run(QStringLiteral("UpdatePackages"), {onlyTrusted, QStringList(m_found)},
        [this](bool succeeded) { set(succeeded ? Installed : Available, m_error); });
}

void Updates::restart()
{
    QCoreApplication::exit(restartCode);
}

void Updates::run(const QString &method, const QVariantList &arguments, std::function<void(bool)> then)
{
    m_then = std::move(then);
    m_error.clear();
    auto *created = new QDBusPendingCallWatcher(
        QDBusConnection::systemBus().asyncCall(call(path, interface, QStringLiteral("CreateTransaction"), {})), this);
    connect(created, &QDBusPendingCallWatcher::finished, this, [this, created, method, arguments] {
        created->deleteLater();
        const QDBusPendingReply<QDBusObjectPath> reply = *created;
        if (reply.isError()) {
            m_error = reply.error().message();
            return done(false);
        }
        m_transaction = reply.value().path();
        listen(true);
        // Without it the system refuses what needs a password, rather than
        // ask for it. A look of the app's own never asks.
        if (m_state == Checking || m_state == Installing)
            QDBusConnection::systemBus().asyncCall(call(m_transaction, transactionInterface, QStringLiteral("SetHints"),
                {QStringList(QStringLiteral("interactive=true"))}));
        auto *started = new QDBusPendingCallWatcher(
            QDBusConnection::systemBus().asyncCall(call(m_transaction, transactionInterface, method, arguments)), this);
        connect(started, &QDBusPendingCallWatcher::finished, this, [this, started] {
            started->deleteLater();
            // Otherwise its signals tell how it goes.
            if (started->isError()) {
                m_error = started->error().message();
                done(false);
            }
        });
    });
}

void Updates::listen(bool on)
{
    QDBusConnection bus = QDBusConnection::systemBus();
    const auto one = [&](const QString &in, const QString &name, const char *slot) {
        if (on)
            bus.connect(service, m_transaction, in, name, this, slot);
        else
            bus.disconnect(service, m_transaction, in, name, this, slot);
    };
    one(transactionInterface, QStringLiteral("Package"), SLOT(package(uint, QString, QString)));
    one(transactionInterface, QStringLiteral("ErrorCode"), SLOT(errorCode(uint, QString)));
    one(transactionInterface, QStringLiteral("Finished"), SLOT(finished(uint, uint)));
    one(propertiesInterface, QStringLiteral("PropertiesChanged"),
        SLOT(propertiesChanged(QString, QVariantMap, QStringList)));
}

void Updates::package(uint, const QString &id, const QString &)
{
    // name;version;architecture;repository
    const QStringList parts = id.split(QLatin1Char(';'));
    if (m_state == Installing || parts.value(0) != QLatin1String(PIXVITTA_ID))
        return;
    m_found = id;
    m_version = parts.value(1).replace(QLatin1Char('~'), QLatin1Char('-'));
}

void Updates::errorCode(uint, const QString &details)
{
    m_error = details.section(QLatin1Char('\n'), 0, 0);
}

void Updates::propertiesChanged(const QString &, const QVariantMap &changedProperties, const QStringList &)
{
    const auto percentage = changedProperties.constFind(QStringLiteral("Percentage"));
    // 101 is for not knowing.
    if (m_state != Installing || percentage == changedProperties.constEnd() || percentage->toInt() > 100)
        return;
    m_percent = percentage->toInt();
    emit changed();
}

void Updates::finished(uint exit, uint)
{
    done(exit == exitSuccess);
}

void Updates::done(bool succeeded)
{
    if (!m_transaction.isEmpty())
        listen(false);
    m_transaction.clear();
    if (succeeded)
        m_error.clear();
    if (const auto then = std::exchange(m_then, nullptr))
        then(succeeded);
}

void Updates::set(State state, const QString &problem)
{
    m_state = state;
    m_problem = problem;
    emit changed();
}
