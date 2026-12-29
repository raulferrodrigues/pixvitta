#include "imageitem.h"

#include "bench.h"
#include "fetch.h"
#include "viewer.h"

#include <QGuiApplication>
#include <QMutex>
#include <QQuickWindow>
#include <QSGGeometryNode>
#include <QSGImageNode>
#include <QSGTextureMaterial>
#include <QThread>
#include <QThreadPool>

#include <cmath>
#include <utility>

namespace Pixvitta {

namespace {

// How long the previous picture stays while nothing of the new one is ready.
constexpr int staleMilliseconds = 120;
// A decoded neighbour larger than this isn't kept: about 50 megapixels.
constexpr qsizetype largestPreload = 200 * 1024 * 1024;

QThreadPool *decoders()
{
    static QThreadPool *pool = [] {
        auto *decoders = new QThreadPool(qApp);
        // The file being looked at, and one that was just left or comes next.
        decoders->setMaxThreadCount(3);
        return decoders;
    }();
    return pool;
}

// For the many small pictures of a list, so they never keep the file being
// looked at waiting.
QThreadPool *thumbnailMakers()
{
    static QThreadPool *pool = [] {
        auto *makers = new QThreadPool(qApp);
        makers->setMaxThreadCount(qBound(1, QThread::idealThreadCount() / 2, 4));
        return makers;
    }();
    return pool;
}

// A picture that covers a rounded rectangle.
class CoverNode : public QSGGeometryNode
{
public:
    CoverNode()
        : m_geometry(QSGGeometry::defaultAttributes_TexturedPoint2D(), 4 * (cornerSteps + 1))
    {
        m_geometry.setDrawingMode(QSGGeometry::DrawTriangleStrip);
        m_material.setFiltering(QSGTexture::Linear);
        m_material.setMipmapFiltering(QSGTexture::Linear);
        m_material.setFlag(QSGMaterial::Blending);
        setGeometry(&m_geometry);
        setMaterial(&m_material);
    }

    void setTexture(QSGTexture *texture)
    {
        m_texture.reset(texture);
        m_material.setTexture(texture);
        markDirty(DirtyMaterial);
    }

    void setShape(const QSizeF &size, qreal radius)
    {
        const QSizeF picture = m_texture->textureSize();
        const qreal scale = qMax(size.width() / picture.width(), size.height() / picture.height());
        const QSizeF covered = size / scale;
        const QPointF corner((picture.width() - covered.width()) / 2, (picture.height() - covered.height()) / 2);
        radius = qMin(radius, qMin(size.width(), size.height()) / 2);
        QSGGeometry::TexturedPoint2D *point = m_geometry.vertexDataAsTexturedPoint2D();
        const auto add = [&](qreal x, qreal y) {
            (point++)->set(float(x), float(y), float((corner.x() + x / scale) / picture.width()),
                           float((corner.y() + y / scale) / picture.height()));
        };
        // Upright slices, from the left corners to the right ones.
        for (int side = 0; side < 2; ++side) {
            for (int step = 0; step <= cornerSteps; ++step) {
                const qreal angle = M_PI_2 * (side == 0 ? step : cornerSteps - step) / cornerSteps;
                const qreal x = radius * (1 - std::cos(angle));
                const qreal y = radius * (1 - std::sin(angle));
                add(side == 0 ? x : size.width() - x, y);
                add(side == 0 ? x : size.width() - x, size.height() - y);
            }
        }
        markDirty(DirtyGeometry);
    }

private:
    static constexpr int cornerSteps = 6;

    QSGGeometry m_geometry;
    QSGTextureMaterial m_material;
    std::unique_ptr<QSGTexture> m_texture;
};

} // namespace

// Reads one file for the item. Shared by the item and the job in flight, so
// the core's animation lives until both are done with it; one job runs at a
// time.
struct ImageItem::Reader
{
    ~Reader() { pv_animation_release(animation); }

    // Calls `result` on the GUI thread, if the item still wants to hear from
    // this reader by then.
    template<typename Result>
    void tell(Result result)
    {
        QMutexLocker lock(&mutex);
        if (item)
            QMetaObject::invokeMethod(item, result, Qt::QueuedConnection);
    }

    bool wanted()
    {
        QMutexLocker lock(&mutex);
        return item != nullptr;
    }

    // For the log.
    QByteArray name;
    // For the benchmark: which file, for what.
    int index = -1;
    const char *role = "";
    // What to read, each unless it isn't wanted. The `read` ones are only used
    // on the GUI thread, and say that a job has taken it on.
    std::unique_ptr<Fetch> thumbnail, media;
    bool thumbnailRead = false, mediaRead = false;
    bool video = false;
    bool thumbnailOnly = false;
    bool preload = false;
    // Set by the first job, then only read.
    pv_animation *animation = nullptr;

    // The first frame, for when the item shows this file. Only used on the
    // GUI thread.
    QImage first;
    int firstDuration = 0;

    QMutex mutex;
    // Cleared when the item moves on, so a job that finishes late never
    // reaches an item that is gone.
    ImageItem *item = nullptr;
};

ImageItem::ImageItem(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    // For clipRect() to leave out what is scrolled out of view.
    setFlag(ItemObservesViewport);
    m_frameTimer.setSingleShot(true);
    m_frameTimer.setTimerType(Qt::PreciseTimer);
    connect(&m_frameTimer, &QTimer::timeout, this, &ImageItem::endFrame);
    m_staleTimer.setSingleShot(true);
    m_staleTimer.setInterval(staleMilliseconds);
    connect(&m_staleTimer, &QTimer::timeout, this, [this] { show(QImage(), QSizeF()); });
    // After a refresh the file may be there, under the same id.
    connect(Viewer::instance(), &Viewer::collectionChanged, this, [this] {
        if (m_status == Failed) {
            m_loaded.clear();
            scheduleLoad();
        }
    });
}

ImageItem::~ImageItem()
{
    leaveReader(m_reader);
    for (const ReaderHandle &reader : std::as_const(m_preloads))
        leaveReader(reader);
}

void ImageItem::setSource(const QString &source)
{
    if (source == m_source)
        return;
    m_source = source;
    scheduleLoad();
    emit sourceChanged();
}

void ImageItem::setVideo(bool video)
{
    if (video == m_video)
        return;
    m_video = video;
    scheduleLoad();
    emit videoChanged();
}

void ImageItem::setThumbnailOnly(bool thumbnailOnly)
{
    if (thumbnailOnly == m_thumbnailOnly)
        return;
    m_thumbnailOnly = thumbnailOnly;
    scheduleLoad();
    emit thumbnailOnlyChanged();
}

void ImageItem::setNeighbours(const QStringList &neighbours)
{
    if (neighbours == m_neighbours)
        return;
    m_neighbours = neighbours;
    scheduleLoad();
    emit neighboursChanged();
}

void ImageItem::setCover(bool cover)
{
    if (cover == m_cover)
        return;
    m_cover = cover;
    update();
    emit coverChanged();
}

void ImageItem::setRadius(qreal radius)
{
    if (radius == m_radius)
        return;
    m_radius = radius;
    update();
    emit radiusChanged();
}

void ImageItem::setMediaSize(int mediaSize)
{
    if (mediaSize == m_mediaSize)
        return;
    m_mediaSize = mediaSize;
    setZoom(pv_view_pan_by(content(), view(), m_zoom, 0, 0));
    emit mediaSizeChanged();
}

void ImageItem::setStatus(Status status)
{
    if (status == m_status)
        return;
    m_status = status;
    emit statusChanged();
}

void ImageItem::scheduleLoad()
{
    if (m_loadScheduled)
        return;
    m_loadScheduled = true;
    QMetaObject::invokeMethod(this, &ImageItem::load, Qt::QueuedConnection);
}

// Brings the readers in line with the properties, and the status with them: a
// source that is back to what is loaded by now keeps its status.
void ImageItem::load()
{
    m_loadScheduled = false;
    if (m_source.isEmpty())
        setStatus(Empty);
    const bool changed = m_source != m_loaded
        || (m_reader && (m_reader->video != m_video || m_reader->thumbnailOnly != m_thumbnailOnly));
    if (changed) {
        const ReaderHandle left = std::exchange(m_reader, nullptr);
        // A still that was just shown is ready to go back to. An animation
        // has moved on from its first frame.
        if (left && !left->first.isNull() && !left->video && left->first.sizeInBytes() <= largestPreload)
            m_preloads.insert(m_loaded, left);
        else
            leaveReader(left);
        m_frameTimer.stop();
        if (window())
            disconnect(window(), &QQuickWindow::afterAnimating, this, &ImageItem::endFrame);
        m_pending = QImage();
        m_due = true;
        m_loaded = m_source;
        if (m_source.isEmpty()) {
            show(QImage(), QSizeF());
        } else {
            if (!m_picture.isNull())
                m_staleTimer.start();
            setStatus(Loading);
            if (!m_video && !m_thumbnailOnly)
                m_reader = m_preloads.take(m_source);
            if (!m_reader)
                m_reader = startReader(m_source, false);
            else if (!m_reader->first.isNull())
                frameDecoded(m_reader, m_reader->first, m_reader->firstDuration);
        }
    }
    for (auto preload = m_preloads.begin(); preload != m_preloads.end();) {
        if (m_neighbours.contains(preload.key())) {
            ++preload;
        } else {
            leaveReader(preload.value());
            preload = m_preloads.erase(preload);
        }
    }
    if (m_status == Ready)
        preloadNeighbours();
}

void ImageItem::leaveReader(const ReaderHandle &reader)
{
    if (!reader)
        return;
    QMutexLocker lock(&reader->mutex);
    reader->item = nullptr;
}

ImageItem::ReaderHandle ImageItem::startReader(const QString &id, bool preload)
{
    CollectionHandle collection = Viewer::instance()->collection();
    int index = findMedia(collection, id);
    if (index < 0) {
        collection = Viewer::instance()->downloads()->items();
        index = findMedia(collection, id);
    }
    const auto reader = std::make_shared<Reader>();
    reader->name = itemName(collection, index).toUtf8();
    reader->index = index;
    reader->role = m_cover ? "tile" : preload ? "ahead" : "main";
    Bench::mark("want", reader->role, index);
    reader->video = m_video && !preload;
    reader->thumbnailOnly = m_thumbnailOnly && !preload;
    reader->preload = preload;
    reader->item = this;
    const auto arrived = [this, waiting = std::weak_ptr<Reader>(reader)] {
        const ReaderHandle reader = waiting.lock();
        if (reader && reader->wanted())
            readFiles(reader);
    };
    if (reader->thumbnailOnly || (!preload && pv_collection_path(collection.get(), size_t(index))))
        reader->thumbnail = std::make_unique<Fetch>(collection, index, PV_PART_THUMBNAIL, arrived);
    if (!reader->thumbnailOnly)
        reader->media = std::make_unique<Fetch>(collection, index, PV_PART_MEDIA, arrived);
    readFiles(reader);
    return reader;
}

// Reads the files that have arrived and weren't read yet.
void ImageItem::readFiles(const ReaderHandle &reader)
{
    const int status = (reader->thumbnailOnly ? reader->thumbnail : reader->media)->status();
    if (status != PV_OK && status != PV_PENDING) {
        qWarning("Could not get %s: %s", reader->name.constData(), pv_error_string(status));
        reader->tell([this, reader, status] {
            // One made for a neighbour may be the one on screen by now.
            if (status == PV_ERROR_SIGN_IN_REQUIRED && reader == m_reader)
                Viewer::instance()->askToSignIn();
            readFailed(reader);
        });
        return;
    }
    const bool thumbnail = reader->thumbnail && !reader->thumbnailRead && reader->thumbnail->ready();
    const bool media = reader->media && !reader->mediaRead && reader->media->ready();
    reader->thumbnailRead |= thumbnail;
    reader->mediaRead |= media;
    if (thumbnail || media)
        decodeNext(reader, reader->preload ? 0 : 1, thumbnail);
}

void ImageItem::preloadNeighbours()
{
    for (const QString &id : std::as_const(m_neighbours)) {
        if (id != m_loaded && !m_preloads.contains(id))
            m_preloads.insert(id, startReader(id, true));
    }
}

// The thumbnail comes before the first frame, if it was asked for.
void ImageItem::decodeNext(const ReaderHandle &reader, int priority, bool readThumbnail)
{
    // The newest thumbnail first: it is what has just scrolled into view.
    static int thumbnails = 0;
    if (reader->thumbnailOnly)
        priority = ++thumbnails;
    (reader->thumbnailOnly ? thumbnailMakers() : decoders())->start(
        [this, reader, readThumbnail, thumbnailer = Viewer::instance()->thumbnailer()] {
            // `this` may be gone by now: use it only inside tell().
            if (!reader->wanted()) {
                Bench::mark("skip", reader->role, reader->index);
                return;
            }
            const Bench::Work work(reader->role, reader->index, [&] { return reader->wanted(); });
            const auto fail = [&](int status) {
                qWarning("Could not open %s: %s", reader->name.constData(), pv_error_string(status));
                reader->tell([this, reader] { readFailed(reader); });
            };
            if (readThumbnail) {
                pv_thumbnail thumbnail;
                const int status = pv_thumbnailer_load(thumbnailer.get(), reader->thumbnail->get(),
                                                       !reader->thumbnailOnly, &thumbnail);
                if (status == PV_OK) {
                    const QSizeF size(thumbnail.source_width, thumbnail.source_height);
                    reader->tell([this, reader, picture = holdImage(thumbnail.image), size] {
                        thumbnailRead(reader, picture, size);
                    });
                }
                if (reader->thumbnailOnly) {
                    if (status != PV_OK)
                        fail(status);
                    return;
                }
            }
            pv_image *image = nullptr;
            uint32_t duration = 0;
            int status = PV_OK;
            if (reader->video) {
                status = pv_video_first_frame(reader->media->path(), &image);
            } else {
                if (!reader->animation)
                    status = pv_animation_open(reader->media->path(), &reader->animation);
                if (status == PV_OK)
                    status = pv_animation_next_frame(reader->animation, &image, &duration);
            }
            if (status != PV_OK) {
                fail(status);
                return;
            }
            reader->tell([this, reader, frame = holdImage(image), duration] {
                frameDecoded(reader, frame, int(duration));
            });
        },
        priority);
}

void ImageItem::thumbnailRead(const ReaderHandle &reader, const QImage &thumbnail, const QSizeF &contentSize)
{
    if (reader != m_reader || m_status != Loading)
        return;
    Bench::mark("thumbnail", m_cover ? "tile" : "main", reader->index);
    show(thumbnail, contentSize);
    if (reader->thumbnailOnly)
        setStatus(Ready);
}

void ImageItem::frameDecoded(const ReaderHandle &reader, QImage frame, int duration)
{
    if (reader != m_reader) {
        const QString id = m_preloads.key(reader);
        if (id.isEmpty())
            return;
        if (frame.sizeInBytes() > largestPreload) {
            // Stays listed, so it isn't decoded over and over.
            leaveReader(reader);
            m_preloads.insert(id, nullptr);
            return;
        }
        reader->first = frame;
        reader->firstDuration = duration;
        return;
    }
    // Kept for coming back to a still; an animation moves on.
    reader->first = duration == 0 ? frame : QImage();
    m_pending = frame;
    m_pendingDuration = duration;
    showPending();
}

void ImageItem::readFailed(const ReaderHandle &reader)
{
    if (reader != m_reader) {
        // Read again when it is shown, which then says what is wrong.
        const QString id = m_preloads.key(reader);
        if (!id.isEmpty())
            m_preloads.insert(id, nullptr);
        return;
    }
    // An animation that breaks off stays at its last good frame.
    if (m_status == Ready)
        return;
    Bench::mark("failed", m_cover ? "tile" : "main", reader->index);
    show(QImage(), QSizeF());
    setStatus(Failed);
}

// Moves on from the frame on screen, which has had its time. An animation out
// of sight stays at its frame, and so decodes no more, until it is seen again:
// the window then draws, and draws nothing for it before.
void ImageItem::endFrame()
{
    if (window()) {
        // In pixels of the screen. Half of one or less draws nothing worth
        // playing for, and may only be rounding.
        const QSizeF inView = mapRectToScene(clipRect()).size() * window()->effectiveDevicePixelRatio();
        // A window too narrow for its panels gives the item a negative size.
        const bool showing = width() > 0 && height() > 0 && qMin(inView.width(), inView.height()) > 0.5;
        if (!isVisible() || !window()->isExposed() || !showing) {
            connect(window(), &QQuickWindow::afterAnimating, this, &ImageItem::endFrame,
                    Qt::ConnectionType(Qt::UniqueConnection | Qt::SingleShotConnection));
            return;
        }
    }
    m_due = true;
    showPending();
}

void ImageItem::showPending()
{
    if (!m_due || m_pending.isNull())
        return;
    const QImage frame = std::exchange(m_pending, QImage());
    Bench::mark("full", m_cover ? "tile" : "main", m_reader->index);
    show(frame, frame.size());
    setStatus(Ready);
    m_due = false;
    // A still has no duration and nothing more to decode.
    if (m_pendingDuration > 0) {
        m_frameTimer.start(m_pendingDuration);
        decodeNext(m_reader, 1);
    }
    preloadNeighbours();
}

void ImageItem::show(const QImage &picture, const QSizeF &contentSize)
{
    // The first picture of another file.
    if (m_staleTimer.isActive() || m_picture.isNull() || picture.isNull()) {
        m_staleTimer.stop();
        m_dragStart = {1, 0, 0};
        setZoom({1, 0, 0});
    }
    m_picture = picture;
    m_pictureChanged = true;
    update();
    if (contentSize != m_contentSize) {
        m_contentSize = contentSize;
        emit contentSizeChanged();
    }
}

QSGNode *ImageItem::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    if (m_picture.isNull()) {
        delete oldNode;
        return nullptr;
    }
    if (m_pictureChanged && m_reader)
        Bench::mark("paint", m_cover ? "tile" : "main", m_reader->index);
    if (m_cover)
        return updateCoverNode(oldNode);
    auto *node = static_cast<QSGImageNode *>(oldNode);
    if (!node) {
        node = window()->createImageNode();
        node->setOwnsTexture(true);
        // Smooth and mipmapped, as an Image with smooth and mipmap set.
        node->setFiltering(QSGTexture::Linear);
        node->setMipmapFiltering(QSGTexture::Linear);
        m_pictureChanged = true;
    }
    if (m_pictureChanged) {
        node->setTexture(window()->createTextureFromImage(m_picture, QQuickWindow::TextureHasMipmaps));
        m_pictureChanged = false;
    }
    const pv_rect rect = pv_view_zoomed(content(), view(), m_zoom);
    node->setRect(QRectF(rect.x, rect.y, rect.width, rect.height));
    return node;
}

QSGNode *ImageItem::updateCoverNode(QSGNode *oldNode)
{
    auto *node = static_cast<CoverNode *>(oldNode);
    if (!node) {
        node = new CoverNode;
        m_pictureChanged = true;
    }
    if (m_pictureChanged) {
        node->setTexture(window()->createTextureFromImage(m_picture, QQuickWindow::TextureHasMipmaps));
        m_pictureChanged = false;
    }
    node->setShape(size(), m_radius);
    return node;
}

void ImageItem::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    setZoom(pv_view_pan_by(content(), view(), m_zoom, 0, 0));
}

pv_view ImageItem::view() const
{
    return {width(), height(), m_mediaSize};
}

// Before the first picture there is nothing to zoom, and the core's answer
// for an empty size is unzoomed.
void ImageItem::setZoom(const pv_zoom &zoom)
{
    const bool wasZoomed = zoomed();
    m_zoom = zoom;
    update();
    if (zoomed() != wasZoomed)
        emit zoomedChanged();
}

void ImageItem::zoomIn()
{
    setZoom(pv_view_step_zoom(content(), view(), m_zoom, 1));
}

void ImageItem::zoomOut()
{
    setZoom(pv_view_step_zoom(content(), view(), m_zoom, -1));
}

void ImageItem::wheelZoom(qreal notches, qreal x, qreal y)
{
    zoomBy(pv_view_wheel_zoom_factor(notches), x, y);
}

void ImageItem::touchpadZoom(qreal pixels, qreal x, qreal y)
{
    zoomBy(pv_view_touchpad_zoom_factor(pixels), x, y);
}

void ImageItem::zoomBy(qreal factor, qreal x, qreal y)
{
    setZoom(pv_view_zoom_by(content(), view(), m_zoom, factor, x, y));
}

void ImageItem::panBy(qreal dx, qreal dy)
{
    setZoom(pv_view_pan_by(content(), view(), m_zoom, dx, dy));
}

void ImageItem::startDrag()
{
    m_dragStart = m_zoom;
}

void ImageItem::dragBy(qreal dx, qreal dy)
{
    // From the pan at the start, at today's scale.
    const pv_zoom start = {m_zoom.scale, m_dragStart.pan_x, m_dragStart.pan_y};
    setZoom(pv_view_pan_by(content(), view(), start, dx, dy));
}

} // namespace Pixvitta
