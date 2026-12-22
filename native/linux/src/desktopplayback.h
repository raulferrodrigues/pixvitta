#pragma once

#include "videoitem.h"

#include <QDBusAbstractAdaptor>
#include <QDBusConnection>
#include <QDBusObjectPath>
#include <QElapsedTimer>
#include <QObject>
#include <QPointer>
#include <QStringList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

// Tells the desktop about the video that plays. While it does, the screen
// stays on, unless the window is minimized. From when it is first heard until
// it is gone, media keys and the desktop's own player controls work on it,
// through MPRIS
// (https://specifications.freedesktop.org/mpris-spec/latest/).
//
// Without a session bus it does nothing.
class DesktopPlayback : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(VideoItem *player READ player WRITE setPlayer NOTIFY playerChanged)
    // Whether its window is.
    Q_PROPERTY(bool minimized READ minimized WRITE setMinimized NOTIFY minimizedChanged)

public:
    explicit DesktopPlayback(QObject *parent = nullptr);
    ~DesktopPlayback() override;

    VideoItem *player() const { return m_player; }
    void setPlayer(VideoItem *player);
    bool minimized() const { return m_minimized; }
    void setMinimized(bool minimized);
    // How many there have been, which tells one from the next.
    int videos() const { return m_videos; }

signals:
    void playerChanged();
    void minimizedChanged();

private:
    void update();
    void setKeepingAwake(bool awake);
    void setOffered(bool offered);
    void tellChanged(const QVariantMap &properties);

    QPointer<VideoItem> m_player;
    QDBusConnection m_bus;
    bool m_minimized = false;
    bool m_awake = false;
    // Counts the times it changed; a late answer to an earlier one is undone.
    int m_awakeChanges = 0;
    // What to give back to let the screen turn off, by the service that gave it.
    QHash<QString, uint> m_cookies;
    // The desktop has the player's controls.
    bool m_offered = false;
    QString m_status;
    QVariantMap m_metadata;
    int m_videos = 0;
    // The position the desktop has from here, and since when.
    double m_told = 0;
    QElapsedTimer m_sinceTold;
};

// The two MPRIS interfaces, on the DesktopPlayback object.
class MprisApp : public QDBusAbstractAdaptor
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.mpris.MediaPlayer2")
    Q_PROPERTY(bool CanQuit READ no CONSTANT)
    Q_PROPERTY(bool CanRaise READ no CONSTANT)
    Q_PROPERTY(bool HasTrackList READ no CONSTANT)
    Q_PROPERTY(QString Identity READ identity CONSTANT)
    Q_PROPERTY(QStringList SupportedUriSchemes READ none CONSTANT)
    Q_PROPERTY(QStringList SupportedMimeTypes READ none CONSTANT)

public:
    explicit MprisApp(QObject *parent) : QDBusAbstractAdaptor(parent) {}

    bool no() const { return false; }
    QString identity() const;
    QStringList none() const { return {}; }

public slots:
    void Raise() {}
    void Quit() {}
};

class MprisPlayer : public QDBusAbstractAdaptor
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.mpris.MediaPlayer2.Player")
    Q_PROPERTY(QString PlaybackStatus READ status)
    Q_PROPERTY(double Rate READ one WRITE ignore)
    Q_PROPERTY(double MinimumRate READ one CONSTANT)
    Q_PROPERTY(double MaximumRate READ one CONSTANT)
    Q_PROPERTY(QVariantMap Metadata READ metadata)
    Q_PROPERTY(double Volume READ one WRITE ignore)
    Q_PROPERTY(qlonglong Position READ position)
    Q_PROPERTY(bool CanGoNext READ no CONSTANT)
    Q_PROPERTY(bool CanGoPrevious READ no CONSTANT)
    Q_PROPERTY(bool CanPlay READ yes CONSTANT)
    Q_PROPERTY(bool CanPause READ yes CONSTANT)
    Q_PROPERTY(bool CanSeek READ yes CONSTANT)
    Q_PROPERTY(bool CanControl READ yes CONSTANT)

public:
    explicit MprisPlayer(QObject *parent) : QDBusAbstractAdaptor(parent) {}

    QString status() const;
    double one() const { return 1; }
    QVariantMap metadata() const;
    qlonglong position() const;
    bool yes() const { return true; }
    bool no() const { return false; }
    // The volume is a setting of the app's, which the desktop isn't told.
    void ignore(double) {}

public slots:
    void Next() {}
    void Previous() {}
    void Pause();
    void PlayPause();
    void Stop();
    void Play();
    void Seek(qlonglong microseconds);
    void SetPosition(const QDBusObjectPath &track, qlonglong microseconds);
    void OpenUri(const QString &) {}

signals:
    void Seeked(qlonglong Position);

private:
    VideoItem *player() const;
    // Tells one video from another without its name, as the desktop may show
    // this while it is locked.
    QDBusObjectPath track() const;
};
