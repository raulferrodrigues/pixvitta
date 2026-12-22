#pragma once

#include <QByteArray>
#include <QList>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

// Keeps one Pixvitta running: the first holds a name on the session bus, and
// the ones started after it hand it what they were asked to open and quit.
//
// It answers to org.freedesktop.Application
// (https://specifications.freedesktop.org/desktop-entry-spec/latest/dbus.html).
// Without a session bus every launch is an app of its own.
class RunningApp : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.Application")

public:
    explicit RunningApp(QObject *parent = nullptr);

    // Gives `locations` to the app that already runs. False when there is
    // none, and this one is now the one that runs. `activationToken` is what
    // the desktop gave this launch to let its window take the focus.
    bool handOver(const QList<QByteArray> &locations, const QByteArray &activationToken);

public slots:
    void Activate(const QVariantMap &platformData);
    void Open(const QStringList &uris, const QVariantMap &platformData);
    void ActivateAction(const QString &, const QVariantList &, const QVariantMap &) {}

signals:
    // Another launch wants these open, and the window in front. There may be
    // no locations.
    void asked(const QList<QByteArray> &locations);
};

// The locations among the arguments the app was started with, ready to open
// from any folder. A path need not be valid text.
QList<QByteArray> locationsIn(const QList<QByteArray> &arguments);
