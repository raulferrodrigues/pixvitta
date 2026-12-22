#pragma once

#include <QByteArray>
#include <QList>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

class QWindow;

// What the desktop gives an app that it starts, to let its window take the
// focus: a token on Wayland, and on X11 an ID that has the time of the click.
struct Launch
{
    QByteArray activationToken, startupId;
};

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
    // none, and this one is now the one that runs.
    bool handOver(const QList<QByteArray> &locations, const Launch &launch);

public slots:
    void Activate(const QVariantMap &platformData);
    void Open(const QStringList &uris, const QVariantMap &platformData);
    void ActivateAction(const QString &, const QVariantList &, const QVariantMap &) {}

signals:
    // Another launch wants these open, and the window in front. There may be
    // no locations.
    void asked(const QList<QByteArray> &locations, const Launch &by);
};

// Shows the window of the app that runs in place of one of its own for a
// launch.
void bringToFront(QWindow *window, const Launch &launch);

// The locations among the arguments the app was started with, ready to open
// from any folder. A path need not be valid text.
QList<QByteArray> locationsIn(const QList<QByteArray> &arguments);
