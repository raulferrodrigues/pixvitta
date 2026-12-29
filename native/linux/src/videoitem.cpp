#include "videoitem.h"

#include "viewer.h"

#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QOpenGLFunctions>
#include <QQuickOpenGLUtils>

namespace {

void *getProcAddress(void *, const char *name)
{
    QOpenGLContext *context = QOpenGLContext::currentContext();
    return context ? reinterpret_cast<void *>(context->getProcAddress(name)) : nullptr;
}

// A source that comes this soon after the last one is one of many being
// passed, as when Next is held down.
constexpr int passingMilliseconds = 150;
// How long such a source has to stay before it is loaded: longer than the
// time between the repeats of a held key.
constexpr int settleMilliseconds = 80;

// Lives on the render thread. Its core renderer keeps libmpv alive until Qt
// deletes it there, with the OpenGL context current, even if the item has
// already gone.
class VideoRenderer : public QQuickFramebufferObject::Renderer
{
public:
    ~VideoRenderer() override { pv_video_renderer_destroy(m_renderer); }

    void synchronize(QQuickFramebufferObject *item) override
    {
        // The render context is created here, on the render thread with the
        // context current, the first time the item is drawn.
        auto *video = static_cast<VideoItem *>(item);
        pv_player *player = video->player();
        bool created = false;
        if (!m_renderer && player) {
            const int status = pv_video_renderer_create(player, getProcAddress, nullptr, &m_renderer);
            if (status != PV_OK)
                qWarning("Could not create the video renderer: %s", pv_error_string(status));
            created = status == PV_OK;
        }
        m_started = !video->loadPending() && !video->videoSize().isEmpty();
        // The load runs on the GUI thread: libmpv forbids its render thread
        // from calling anything but the render API. libmpv drops the video
        // track when a render context goes away, so a file still playing
        // from an earlier renderer is loaded again.
        if (m_renderer && (created || video->loadPending())) {
            QMetaObject::invokeMethod(
                video, [video, created] { video->loadPendingSource(created); }, Qt::QueuedConnection);
        }
    }

    QOpenGLFramebufferObject *createFramebufferObject(const QSize &size) override
    {
        return new QOpenGLFramebufferObject(size);
    }

    void render() override
    {
        if (!m_renderer)
            return;
        // libmpv expects default OpenGL state, not whatever Qt left bound.
        QQuickOpenGLUtils::resetOpenGLState();
        QOpenGLFramebufferObject *fbo = framebufferObject();
        // libmpv waits for its frames to be drawn, so draw them all, even
        // those that must not be seen.
        pv_video_renderer_render(m_renderer, int(fbo->handle()), fbo->width(), fbo->height(), false);
        QQuickOpenGLUtils::resetOpenGLState();
        if (!m_started) {
            QOpenGLFunctions *gl = QOpenGLContext::currentContext()->functions();
            fbo->bind();
            gl->glClearColor(0, 0, 0, 0);
            gl->glClear(GL_COLOR_BUFFER_BIT);
        }
    }

private:
    pv_video_renderer *m_renderer = nullptr;
    // The video that plays is the item's source.
    bool m_started = false;
};

} // namespace

VideoItem::VideoItem(QQuickItem *parent)
    : QQuickFramebufferObject(parent)
{
    const int status = pv_player_create(&m_player);
    if (status != PV_OK) {
        qWarning("Could not start the video player: %s", pv_error_string(status));
        return;
    }
    // The core's wake-up callback runs on libmpv's threads, so it only passes
    // the wake-up on to the GUI thread.
    pv_player_set_wakeup_callback(
        m_player,
        [](void *ctx) {
            QMetaObject::invokeMethod(static_cast<VideoItem *>(ctx), &VideoItem::wake,
                                      Qt::QueuedConnection);
        },
        this);
    m_loadDelay.setSingleShot(true);
    m_loadDelay.setInterval(settleMilliseconds);
    // Drawing it again loads it.
    connect(&m_loadDelay, &QTimer::timeout, this, [this] { update(); });
    // After a refresh the file may be there, under the same id.
    connect(Viewer::instance(), &Viewer::collectionChanged, this, [this] {
        if (m_failed)
            loadSource();
    });
}

VideoItem::~VideoItem()
{
    pv_player_destroy(m_player);
}

// Takes in what the core has to show: a frame, which Qt draws by calling
// render(), and where playback is.
void VideoItem::wake()
{
    update();
    updatePlayback();
}

void VideoItem::updatePlayback()
{
    pv_playback playback;
    // Until a waiting load runs, the core still has the previous file.
    if (m_loadPending || pv_player_playback(m_player, &playback) != PV_OK)
        return;
    setVideoSize(QSizeF(playback.width, playback.height));
    const bool failed = playback.failed || (m_fetch && !m_fetch->pending() && !m_fetch->ready());
    if (failed != m_failed) {
        m_failed = failed;
        emit failedChanged();
    }
    if (playback.paused != m_paused && !m_source.isEmpty()) {
        m_paused = playback.paused;
        emit pausedChanged();
    }
    if (playback.position != m_position || playback.duration != m_duration) {
        m_position = playback.position;
        m_duration = playback.duration;
        m_hasSound = playback.has_sound;
        emit playbackChanged();
    }
}

void VideoItem::setVideoSize(const QSizeF &size)
{
    if (size == m_videoSize)
        return;
    m_videoSize = size;
    // To be seen, or no longer seen.
    update();
    emit videoSizeChanged();
}

QQuickFramebufferObject::Renderer *VideoItem::createRenderer() const
{
    return new VideoRenderer;
}

void VideoItem::setSource(const QString &source)
{
    if (source == m_source)
        return;
    m_source = source;
    // Loading every video passed would hold up the GUI thread.
    if (m_sinceSource.isValid() && m_sinceSource.elapsed() < passingMilliseconds)
        m_loadDelay.start();
    else
        m_loadDelay.stop();
    m_sinceSource.start();
    loadSource();
    emit sourceChanged();
}

void VideoItem::loadSource()
{
    // Stopping can't wait: the item is hidden and won't be drawn. A file is
    // loaded on the next draw instead (loadPendingSource), once the render
    // context exists; libmpv started without one shows no picture. The one
    // before it must not be heard until then.
    if (m_player && m_loaded)
        pv_player_stop(m_player);
    m_loaded = false;
    m_loadPending = false;
    m_fetch.reset();
    updatePlayback();
    m_loadPending = !m_source.isEmpty();
    if (m_loadPending) {
        const CollectionHandle &collection = Viewer::instance()->collection();
        // Drawing it again loads it.
        m_fetch = std::make_unique<Fetch>(collection, findMedia(collection, m_source), PV_PART_MEDIA, [this] { update(); });
    }
    update();
    const bool paused = !m_autoplay;
    if (paused != m_paused) {
        m_paused = paused;
        emit pausedChanged();
    }
}

void VideoItem::loadPendingSource(bool reload)
{
    if (!m_player || !m_fetch || !(m_loadPending || reload) || m_fetch->pending()
        || m_loadDelay.isActive())
        return;
    m_loadPending = false;
    if (m_fetch->ready()) {
        pv_player_load(m_player, m_fetch->path(), m_paused);
        m_loaded = true;
    }
    updatePlayback();
}

void VideoItem::setAutoplay(bool autoplay)
{
    if (autoplay == m_autoplay)
        return;
    m_autoplay = autoplay;
    emit autoplayChanged();
}

void VideoItem::setLooping(bool looping)
{
    if (looping == m_looping)
        return;
    m_looping = looping;
    if (m_player)
        pv_player_set_looping(m_player, looping);
    emit loopingChanged();
}

// A pause made while a load is waiting goes with the load.
void VideoItem::setPaused(bool paused)
{
    if (paused == m_paused)
        return;
    m_paused = paused;
    if (m_player && !m_loadPending)
        pv_player_set_paused(m_player, paused);
    emit pausedChanged();
}

void VideoItem::seek(double position)
{
    // Until a waiting load runs, the core still has the previous file.
    if (!m_player || m_loadPending)
        return;
    pv_player_seek(m_player, position);
    updatePlayback();
}

void VideoItem::seekBy(double seconds)
{
    if (m_player && !m_loadPending)
        pv_player_seek_by(m_player, seconds);
}

void VideoItem::setVolume(double volume)
{
    if (volume == m_volume)
        return;
    m_volume = volume;
    if (m_player)
        pv_player_set_volume(m_player, volume);
    emit volumeChanged();
}

void VideoItem::setMuted(bool muted)
{
    if (muted == m_muted)
        return;
    m_muted = muted;
    if (m_player)
        pv_player_set_muted(m_player, muted);
    emit mutedChanged();
}
