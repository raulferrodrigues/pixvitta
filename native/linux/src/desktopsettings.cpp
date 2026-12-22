#include "desktopsettings.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>

namespace {

const QString service = QStringLiteral("org.freedesktop.portal.Desktop");
const QString path = QStringLiteral("/org/freedesktop/portal/desktop");
const QString interface = QStringLiteral("org.freedesktop.portal.Settings");

// The setting meant for this, which few desktops have yet, and GTK's older one.
const QString appearance = QStringLiteral("org.freedesktop.appearance");
const QString reducedMotion = QStringLiteral("reduced-motion");
const QString gnome = QStringLiteral("org.gnome.desktop.interface");
const QString animations = QStringLiteral("enable-animations");

} // namespace

DesktopSettings::DesktopSettings(QObject *parent)
    : QObject(parent)
{
    QDBusConnection::sessionBus().connect(service, path, interface, QStringLiteral("SettingChanged"),
                                          this, SLOT(settingChanged(QString, QString, QDBusVariant)));
    read(appearance, reducedMotion);
    read(gnome, animations);
}

void DesktopSettings::read(const QString &group, const QString &key)
{
    QDBusMessage message = QDBusMessage::createMethodCall(service, path, interface, QStringLiteral("Read"));
    message.setArguments({group, key});
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, key] {
        const QDBusPendingReply<QDBusVariant> reply = *watcher;
        // An error means that the desktop doesn't have the setting.
        if (reply.isValid())
            take(key, reply.value().variant());
        watcher->deleteLater();
    });
}

void DesktopSettings::settingChanged(const QString &group, const QString &key, const QDBusVariant &value)
{
    if ((group == appearance && key == reducedMotion) || (group == gnome && key == animations))
        take(key, value.variant());
}

void DesktopSettings::take(const QString &key, const QVariant &value)
{
    // Read wraps the value twice.
    if (value.canConvert<QDBusVariant>()) {
        take(key, value.value<QDBusVariant>().variant());
        return;
    }
    const bool before = lessMotion();
    if (key == reducedMotion)
        m_reducedMotion = value.toUInt() == 1;
    else
        m_animations = value.toBool();
    if (lessMotion() != before)
        emit lessMotionChanged();
}
