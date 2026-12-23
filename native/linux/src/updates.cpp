#include "updates.h"

#include "buildinfo.h"

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>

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
    auto *watcher = new QDBusServiceWatcher(
        service, QDBusConnection::systemBus(), QDBusServiceWatcher::WatchForUnregistration, this);
    connect(watcher, &QDBusServiceWatcher::serviceUnregistered, this, [this] {
        // PackageKit also ends by itself when it has nothing to do.
        if (m_transaction.isEmpty())
            return;
        m_error = tr("The system's installer stopped.");
        done(false);
    });
    connect(&m_timer, &QTimer::timeout, this, [this] {
        m_timer.start(laterLooks);
        look();
    });
    m_timer.start(firstLook);
}

void Updates::look()
{
    if (m_then || m_state == Installed)
        return;
    find([this, before = m_found](bool succeeded) {
        // The user may have asked for a step meanwhile, which waited for this.
        if (m_state == Checking)
            refresh();
        else if (m_state == Installing && m_found.isEmpty())
            set(UpToDate);
        else if (m_state == Installing)
            update();
        else if (succeeded && m_found != before)
            set(m_found.isEmpty() ? Idle : Available);
    });
}

void Updates::find(std::function<void(bool)> then)
{
    m_seen.clear();
    run(QStringLiteral("GetUpdates"), {filterNone}, [this, then = std::move(then)](bool succeeded) {
        if (succeeded)
            m_found = m_seen;
        then(succeeded);
    });
}

void Updates::check()
{
    if (m_state != Idle && m_state != UpToDate)
        return;
    set(Checking);
    if (!m_then)
        refresh();
}

void Updates::refresh()
{
    run(QStringLiteral("RefreshCache"), {false}, [this](bool refreshed) {
        // It fails when any of the system's repositories does, and the app's
        // may still have been read.
        find([this, refreshed, problem = m_error](bool succeeded) {
            if (succeeded && !m_found.isEmpty())
                set(Available);
            else if (refreshed && succeeded)
                set(UpToDate);
            else
                set(Idle, refreshed ? m_error : problem);
        });
    });
}

void Updates::install()
{
    if (m_state != Available)
        return;
    m_percent = 0;
    set(Installing);
    if (!m_then)
        update();
}

void Updates::update()
{
    m_percent = 0;
    run(QStringLiteral("UpdatePackages"), {onlyTrusted, QStringList(m_found)}, [this](bool succeeded) {
        if (succeeded)
            return set(Installed);
        // The system may know a newer version by now, and that one no longer.
        find([this, tried = m_found, problem = m_error](bool) {
            if (m_found.isEmpty())
                set(UpToDate);
            else
                set(Available, m_found == tried ? problem : QString());
        });
    });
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
        connect(started, &QDBusPendingCallWatcher::finished, this, [this, started, transaction = m_transaction] {
            started->deleteLater();
            // Otherwise its signals tell how it goes.
            if (started->isError() && transaction == m_transaction) {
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

QString Updates::version() const
{
    return m_found.section(QLatin1Char(';'), 1, 1).replace(QLatin1Char('~'), QLatin1Char('-'));
}

void Updates::package(uint, const QString &id, const QString &)
{
    if (id.section(QLatin1Char(';'), 0, 0) == QLatin1String(PIXVITTA_ID))
        m_seen = id;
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
