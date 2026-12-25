#pragma once

#include "corehandles.h"

#include <QHash>
#include <QQuickItem>
#include <QStringList>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

// The statically linked libheif has its own global ImageItem.
namespace Pixvitta {

// A QML item that shows a file from the core, fitted to the item: an image,
// which plays if it is animated, or the first frame of a video, or only the
// thumbnail of either. Until a file in a folder is decoded it shows the
// thumbnail, if there is one, at the same size; LoadingOverlay is for files
// that take longer.
// Frames are decoded on worker threads, one ahead of the one on screen; each
// is shown for as long as the core says, and an animation out of sight waits.
// It can be zoomed and panned; QML forwards the gestures, the core keeps them
// within its limits, and a new source starts unzoomed.
class ImageItem : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    // A media id, of the open collection or of a download; empty shows nothing. Changes to the properties that say
    // what to show take effect together, on the next turn of the event loop.
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)
    // The source is a video. A thumbnail comes without knowing it.
    Q_PROPERTY(bool video READ video WRITE setVideo NOTIFY videoChanged)
    // Shows only the thumbnail, made if need be, at the size of the file's
    // own picture. For a video that is about to play.
    Q_PROPERTY(bool thumbnailOnly READ thumbnailOnly WRITE setThumbnailOnly NOTIFY thumbnailOnlyChanged)
    // Ids of the images likely to be shown next. They are decoded once the
    // source is, and are then shown at once.
    Q_PROPERTY(QStringList neighbours READ neighbours WRITE setNeighbours NOTIFY neighboursChanged)
    // Fills the item, cutting off what doesn't fit, with rounded corners. Their
    // edges are not smooth; draw a border over them. It can't be zoomed.
    Q_PROPERTY(bool cover READ cover WRITE setCover NOTIFY coverChanged)
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged)
    // A Settings.MediaSize.
    Q_PROPERTY(int mediaSize READ mediaSize WRITE setMediaSize NOTIFY mediaSizeChanged)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    // The size of the file's own picture, once known.
    Q_PROPERTY(QSizeF contentSize READ contentSize NOTIFY contentSizeChanged)
    // Zoomed in past the fit, so dragging and the wheel pan.
    Q_PROPERTY(bool zoomed READ zoomed NOTIFY zoomedChanged)

public:
    // Loading also while it shows the thumbnail.
    enum Status { Empty, Loading, Ready, Failed };
    Q_ENUM(Status)

    explicit ImageItem(QQuickItem *parent = nullptr);
    ~ImageItem() override;

    QString source() const { return m_source; }
    void setSource(const QString &source);
    bool video() const { return m_video; }
    void setVideo(bool video);
    bool thumbnailOnly() const { return m_thumbnailOnly; }
    void setThumbnailOnly(bool thumbnailOnly);
    QStringList neighbours() const { return m_neighbours; }
    void setNeighbours(const QStringList &neighbours);
    bool cover() const { return m_cover; }
    void setCover(bool cover);
    qreal radius() const { return m_radius; }
    void setRadius(qreal radius);
    int mediaSize() const { return m_mediaSize; }
    void setMediaSize(int mediaSize);
    Status status() const { return m_status; }
    QSizeF contentSize() const { return m_contentSize; }
    bool zoomed() const { return m_zoom.scale > 1; }

    // Zoom by one step around the item's centre.
    Q_INVOKABLE void zoomIn();
    Q_INVOKABLE void zoomOut();
    // Zoom around the point (x, y) of the item for a wheel turn of
    // `notches`, or a touchpad scroll of `pixels`; positive zooms in.
    Q_INVOKABLE void wheelZoom(qreal notches, qreal x, qreal y);
    Q_INVOKABLE void touchpadZoom(qreal pixels, qreal x, qreal y);
    // Zoom by a scale factor around (x, y), as for a pinch.
    Q_INVOKABLE void zoomBy(qreal factor, qreal x, qreal y);
    Q_INVOKABLE void panBy(qreal dx, qreal dy);
    // A drag pans by how far the pointer has moved since it started, so the
    // content stays at its edge until the pointer comes back past it.
    Q_INVOKABLE void startDrag();
    Q_INVOKABLE void dragBy(qreal dx, qreal dy);

signals:
    void sourceChanged();
    void videoChanged();
    void thumbnailOnlyChanged();
    void neighboursChanged();
    void coverChanged();
    void radiusChanged();
    void mediaSizeChanged();
    void statusChanged();
    void contentSizeChanged();
    void zoomedChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;

private:
    QSGNode *updateCoverNode(QSGNode *oldNode);

    struct Reader;
    using ReaderHandle = std::shared_ptr<Reader>;

    void scheduleLoad();
    void load();
    void leaveReader(const ReaderHandle &reader);
    ReaderHandle startReader(const QString &id, bool preload);
    void readFiles(const ReaderHandle &reader);
    void decodeNext(const ReaderHandle &reader, int priority, bool readThumbnail = false);
    void thumbnailRead(const ReaderHandle &reader, const QImage &thumbnail, const QSizeF &contentSize);
    void frameDecoded(const ReaderHandle &reader, QImage frame, int duration);
    void readFailed(const ReaderHandle &reader);
    void endFrame();
    void showPending();
    void show(const QImage &picture, const QSizeF &contentSize);
    void preloadNeighbours();
    pv_view view() const;
    pv_size content() const { return {m_contentSize.width(), m_contentSize.height()}; }
    void setStatus(Status status);
    void setZoom(const pv_zoom &zoom);

    QString m_source;
    bool m_video = false;
    bool m_thumbnailOnly = false;
    QStringList m_neighbours;
    bool m_cover = false;
    qreal m_radius = 0;
    int m_mediaSize = PV_MEDIA_NATIVE_OR_SMALLER;
    Status m_status = Empty;

    bool m_loadScheduled = false;
    // What the reader reads, and so what the item shows or is about to.
    QString m_loaded;
    ReaderHandle m_reader;
    // Readers of the neighbours, by media id.
    QHash<QString, ReaderHandle> m_preloads;

    // On screen. It stays for a moment after the source changes, so moving
    // to a file that loads quickly doesn't flash the background.
    QImage m_picture;
    bool m_pictureChanged = false;
    QSizeF m_contentSize;
    QTimer m_staleTimer;

    // The next frame of an animation, and the time the one on screen has.
    QImage m_pending;
    int m_pendingDuration = 0;
    QTimer m_frameTimer;
    // The frame on screen has had its time, and the item can be seen.
    bool m_due = false;

    pv_zoom m_zoom = {1, 0, 0};
    pv_zoom m_dragStart = {1, 0, 0};
};

} // namespace Pixvitta
