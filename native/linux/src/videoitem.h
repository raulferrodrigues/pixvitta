#pragma once

#include "fetch.h"

#include <QElapsedTimer>
#include <QQuickFramebufferObject>
#include <QSizeF>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

// A QML item that shows the core's video player. libmpv draws each frame
// into this item's framebuffer on Qt's render thread. It fills the item, so
// give the item the video's shape; until a video starts it is see-through.
class VideoItem : public QQuickFramebufferObject
{
    Q_OBJECT
    QML_ELEMENT
    // A media id; empty stops playback.
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)
    // Whether a new source starts playing, or waits on its first frame.
    Q_PROPERTY(bool autoplay READ autoplay WRITE setAutoplay NOTIFY autoplayChanged)
    // Starts again at its end, instead of pausing there.
    Q_PROPERTY(bool looping READ looping WRITE setLooping NOTIFY loopingChanged)
    // Unpausing a video that is at its end plays it from the beginning.
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    // The size to show the video at. Empty until it starts.
    Q_PROPERTY(QSizeF videoSize READ videoSize NOTIFY videoSizeChanged)
    // The source can't be played.
    Q_PROPERTY(bool failed READ failed NOTIFY failedChanged)
    // In seconds, as the core reports them. 0 until a file starts playing.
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
    bool autoplay() const { return m_autoplay; }
    void setAutoplay(bool autoplay);
    bool looping() const { return m_looping; }
    void setLooping(bool looping);
    bool paused() const { return m_paused; }
    void setPaused(bool paused);
    QSizeF videoSize() const { return m_videoSize; }
    bool failed() const { return m_failed; }
    double position() const { return m_position; }
    double duration() const { return m_duration; }
    // Whether it has any, muted or not. Changes with the duration.
    bool hasSound() const { return m_hasSound; }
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
    // Loads the source if a load is pending, or anyway with `reload`, unless
    // its file is still on its way. The
    // renderer posts it to the GUI thread once libmpv's render context
    // exists.
    void loadPendingSource(bool reload);

signals:
    void sourceChanged();
    void autoplayChanged();
    void loopingChanged();
    void pausedChanged();
    void videoSizeChanged();
    void failedChanged();
    void playbackChanged();
    void volumeChanged();
    void mutedChanged();

private:
    void loadSource();
    void wake();
    void updatePlayback();
    void setVideoSize(const QSizeF &size);

    pv_player *m_player = nullptr;
    QString m_source;
    // The source's file. None without a source.
    std::unique_ptr<Fetch> m_fetch;
    // A source set since the last load, waiting for the render context.
    bool m_loadPending = false;
    // Holds back the load while the sources change quickly.
    QTimer m_loadDelay;
    QElapsedTimer m_sinceSource;
    // Whether the core has a file, or is loading one.
    bool m_loaded = false;
    bool m_autoplay = false;
    bool m_looping = true;
    bool m_paused = true;
    QSizeF m_videoSize;
    bool m_failed = false;
    double m_position = 0;
    double m_duration = 0;
    bool m_hasSound = false;
    double m_volume = 1;
    bool m_muted = false;
};
