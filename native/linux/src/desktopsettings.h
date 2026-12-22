#pragma once

#include <QDBusVariant>
#include <QObject>
#include <QtQml/qqmlregistration.h>

// What the user has set for the whole desktop, read from its settings portal
// and followed as it changes. Without a portal it is the defaults, and so is
// what the portal doesn't pass on: Cinnamon's and XFCE's portals leave out
// their own switch for animations.
class DesktopSettings : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // The user wants things to stay still.
    Q_PROPERTY(bool lessMotion READ lessMotion NOTIFY lessMotionChanged)

public:
    explicit DesktopSettings(QObject *parent = nullptr);

    bool lessMotion() const { return m_reducedMotion || !m_animations; }

signals:
    void lessMotionChanged();

private slots:
    void settingChanged(const QString &group, const QString &key, const QDBusVariant &value);

private:
    void read(const QString &group, const QString &key);
    void take(const QString &key, const QVariant &value);

    bool m_reducedMotion = false;
    bool m_animations = true;
};
