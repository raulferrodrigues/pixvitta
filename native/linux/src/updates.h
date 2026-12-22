#pragma once

#include <QDBusObjectPath>
#include <QObject>
#include <QTimer>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <functional>

// Updates of the app's own package, as `Updates` in QML. The package comes
// from an APT repository, so the system finds and installs them; this asks it
// to through PackageKit (https://www.freedesktop.org/software/PackageKit/),
// one step at a time: check, install, restart.
//
// By itself it only looks at what the system already knows, soon after the
// start and every few hours. A check the user asks for has the system read
// its repositories again. Only that one shows problems.
class Updates : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(State state READ state NOTIFY changed)
    // The version there is to install, or that was installed.
    Q_PROPERTY(QString version READ version NOTIFY changed)
    // How much of the installation is done, from 0 to 100.
    Q_PROPERTY(int percent READ percent NOTIFY changed)
    // Why the last step didn't work, or empty.
    Q_PROPERTY(QString problem READ problem NOTIFY changed)
    // There is something new for the user to act on.
    Q_PROPERTY(bool pending READ pending NOTIFY changed)

public:
    enum State {
        // This build isn't a package, or the system has no PackageKit.
        NotPackaged,
        NoInstaller,
        Idle,
        Checking,
        UpToDate,
        Available,
        Installing,
        Installed,
    };
    Q_ENUM(State)

    // What the app's event loop ends with to start the app again.
    static constexpr int restartCode = 100;

    explicit Updates(QObject *parent = nullptr);

    State state() const { return m_state; }
    QString version() const;
    int percent() const { return m_percent; }
    QString problem() const { return m_problem; }
    bool pending() const { return m_state == Available || m_state == Installed; }

    Q_INVOKABLE void check();
    Q_INVOKABLE void install();
    Q_INVOKABLE void restart();

signals:
    void changed();

private slots:
    // What a PackageKit transaction tells.
    void package(uint info, const QString &id, const QString &summary);
    void errorCode(uint code, const QString &details);
    void finished(uint exit, uint runtime);
    void propertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    // Looks at what the system knows, without telling the user of problems.
    void look();
    // Has the system read its repositories again, and looks at what it found.
    void refresh();
    // Installs what was found.
    void update();
    // Puts the update the system knows in `m_found`, or nothing.
    void find(std::function<void(bool)> then);
    // Runs a method in a new transaction, and `then` with whether it worked.
    // One runs at a time.
    void run(const QString &method, const QVariantList &arguments, std::function<void(bool)> then);
    void listen(bool on);
    void done(bool succeeded);
    void set(State state, const QString &problem = {});

    State m_state = Idle;
    QString m_problem;
    int m_percent = 0;
    QTimer m_timer;

    // The transaction that runs, and what it has told so far.
    std::function<void(bool)> m_then;
    QString m_transaction;
    QString m_error;
    // The update of the app's package, as PackageKit names it:
    // name;version;architecture;repository. The one the last look found, and
    // the one that a running look has seen.
    QString m_found;
    QString m_seen;
};
