#pragma once

#include <QQuickFramebufferObject>
#include <QtQml/qqmlregistration.h>

struct pv_player;

// A QML item that shows the core's video player. libmpv draws each frame
// into this item's framebuffer on Qt's render thread.
class VideoItem : public QQuickFramebufferObject
{
    Q_OBJECT
    QML_ELEMENT
    // A MediaFolder path id; empty stops playback.
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    // In seconds, as the core reports them. 0 while nothing is loaded.
    Q_PROPERTY(double position READ position NOTIFY playbackChanged)
    Q_PROPERTY(double duration READ duration NOTIFY playbackChanged)
    // From 0 to 1. Volume and mute stay as set from one video to the next.
    Q_PROPERTY(double volume READ volume WRITE setVolume NOTIFY volumeChanged)
    Q_PROPERTY(bool muted READ muted WRITE setMuted NOTIFY mutedChanged)

public:
    explicit VideoItem(QQuickItem *parent = nullptr);
    ~VideoItem() override;

    Renderer *createRenderer() const override;

    QString source() const { return m_source; }
    void setSource(const QString &source);
    bool paused() const { return m_paused; }
    void setPaused(bool paused);
    double position() const { return m_position; }
    double duration() const { return m_duration; }
    double volume() const { return m_volume; }
    void setVolume(double volume);
    bool muted() const { return m_muted; }
    void setMuted(bool muted);

    // Move to a position, or by a number of seconds (back if negative).
    Q_INVOKABLE void seek(double position);
    Q_INVOKABLE void seekBy(double seconds);

    // Called by the renderer only while the GUI thread is blocked in sync.
    pv_player *player() const { return m_player; }
    bool loadPending() const { return m_loadPending; }
    // Loads the source if a load is pending, or anyway with `reload`. The
    // renderer posts it to the GUI thread once libmpv's render context
    // exists.
    void loadPendingSource(bool reload);

signals:
    void sourceChanged();
    void pausedChanged();
    void playbackChanged();
    void volumeChanged();
    void mutedChanged();

private:
    void wake();
    void setPlayback(double position, double duration);

    pv_player *m_player = nullptr;
    QString m_source;
    // A source set since the last load, waiting for the render context.
    bool m_loadPending = false;
    bool m_paused = false;
    double m_position = 0;
    double m_duration = 0;
    double m_volume = 1;
    bool m_muted = false;
};
