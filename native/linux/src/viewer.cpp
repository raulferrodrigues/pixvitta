#include "viewer.h"

#include <QClipboard>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMimeData>
#include <QQmlEngine>

namespace {

Viewer *theViewer = nullptr;

QUrl fileUrl(const QByteArray &path)
{
    return QUrl::fromLocalFile(QFile::decodeName(path));
}

QString fileName(const char *path)
{
    const QString decoded = QFile::decodeName(path);
    const QString name = QFileInfo(decoded).fileName();
    // The root folder has no name.
    return name.isEmpty() ? decoded : name;
}

} // namespace

Viewer::Viewer(const QString &configDirectory, const QString &thumbnailDirectory)
    : m_library(pv_library_open(QFile::encodeName(configDirectory).constData()))
    , m_thumbnailer(std::shared_ptr<pv_thumbnailer>(
          pv_thumbnailer_create(QFile::encodeName(thumbnailDirectory).constData()), pv_thumbnailer_release))
    , m_settings(new Settings(m_library, this))
    , m_listing(listing())
{
    theViewer = this;
    m_saveTimer.setSingleShot(true);
    m_saveTimer.setInterval(250);
    connect(&m_saveTimer, &QTimer::timeout, this, &Viewer::save);
    connect(m_settings, &Settings::edited, this, [this] {
        m_saveTimer.start();
        if (!(listing() == m_listing)) {
            m_listing = listing();
            refresh();
        }
    });
}

Viewer::~Viewer()
{
    m_pool.waitForDone();
    save();
    pv_library_close(m_library);
    theViewer = nullptr;
}

Viewer *Viewer::instance()
{
    return theViewer;
}

Viewer *Viewer::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(theViewer, QJSEngine::CppOwnership);
    return theViewer;
}

void Viewer::save()
{
    m_saveTimer.stop();
    const int status = pv_library_save(m_library);
    if (status != PV_OK)
        qWarning("Could not save the settings: %s", pv_error_string(status));
}

Viewer::Listing Viewer::listing() const
{
    return {m_settings->fileOrder(), m_settings->reverseFileOrder(), m_settings->includeHidden()};
}

QString Viewer::title() const
{
    return QString::fromUtf8(pv_collection_title(m_collection.get()));
}

bool Viewer::currentIsVideo() const
{
    return pv_collection_kind(m_collection.get(), size_t(m_index)) == PV_MEDIA_VIDEO;
}

QStringList Viewer::neighbours() const
{
    QStringList ids;
    for (const int by : {1, -1}) {
        const int index = stepped(by);
        if (index != m_index && pv_collection_listed_kind(m_collection.get(), size_t(index)) == PV_MEDIA_IMAGE)
            ids.append(mediaId(m_collection, index));
    }
    return ids;
}

int Viewer::stepped(int by) const
{
    const int files = count();
    if (files == 0)
        return m_index;
    const int index = m_index + by;
    if (m_settings->wrapNavigation())
        return (index + files) % files;
    return qBound(0, index, files - 1);
}

void Viewer::step(int by)
{
    setIndex(stepped(by));
}

void Viewer::setIndex(int index)
{
    if (index < 0 || index >= count() || index == m_index)
        return;
    m_index = index;
    emit currentChanged();
}

QVariantList Viewer::recentFolders() const
{
    QVariantList folders;
    for (size_t index = 0; index < pv_library_recent_count(m_library); ++index) {
        const char *path = pv_library_recent_path(m_library, index);
        folders.append(QVariantMap{{QStringLiteral("name"), fileName(path)},
                                   {QStringLiteral("path"), QFile::decodeName(path)}});
    }
    return folders;
}

QUrl Viewer::folderToBrowse() const
{
    const char *folder = m_collection ? pv_collection_location(m_collection.get()) : pv_library_recent_path(m_library, 0);
    const QString parent = folder ? QFileInfo(QFile::decodeName(folder)).path() : QString();
    return QUrl::fromLocalFile(QFileInfo::exists(parent) ? parent : QDir::homePath());
}

void Viewer::openRecent(int index)
{
    if (const char *path = index < 0 ? nullptr : pv_library_recent_path(m_library, size_t(index)))
        open(path);
}

void Viewer::forgetRecent(int index)
{
    pv_library_forget_recent(m_library, size_t(index));
    m_saveTimer.start();
    emit recentFoldersChanged();
}

// Runs `load` on a worker thread and shows the collection it gives, unless
// another load has started by then. `path` is what is being opened.
template<typename Load>
void Viewer::load(const QByteArray &path, Load load)
{
    const int id = ++m_loads;
    setLoading(true);
    m_pool.start([this, id, path, load] {
        pv_collection *result = nullptr;
        const int status = load(&result);
        const CollectionHandle collection = status == PV_OK ? holdCollection(result) : nullptr;
        // The destructor waits for the pool, so the viewer is still here.
        QMetaObject::invokeMethod(
            this,
            [this, id, path, status, collection] {
                if (id == m_loads)
                    loaded(collection, status, path);
            },
            Qt::QueuedConnection);
    });
}

void Viewer::open(const QByteArray &path)
{
    if (path.isEmpty())
        return;
    load(path, [library = m_library, path](pv_collection **out) {
        return pv_library_load(library, path.constData(), out);
    });
}

void Viewer::refresh()
{
    if (!m_collection)
        return;
    load(QByteArray(), [library = m_library, collection = m_collection, index = m_index](pv_collection **out) {
        return pv_library_reload(library, collection.get(), size_t(index), out);
    });
}

// `path` is empty after a refresh.
void Viewer::loaded(const CollectionHandle &collection, int status, const QByteArray &path)
{
    setLoading(false);
    if (!collection) {
        const QString name = path.isEmpty() ? title() : fileName(path.constData());
        setError(status == PV_ERROR_NOT_FOUND ? tr("“%1” no longer exists.").arg(name)
                 : status == PV_ERROR_UNSUPPORTED
                     ? tr("“%1” is not an image or a video Pixvitta can open.").arg(name)
                     : tr("“%1” could not be opened.").arg(name));
        return;
    }
    // A refresh keeps up with moves made while it ran.
    const int kept = path.isEmpty() ? int(pv_collection_find_same(collection.get(), m_collection.get(), size_t(m_index))) : -1;
    m_collection = collection;
    m_index = kept >= 0 ? kept : int(pv_collection_selected(collection.get()));
    pv_library_show(m_library, collection.get());
    m_files.setCollection(collection);
    m_settings->reload();
    m_listing = listing();
    m_saveTimer.start();
    setError(QString());
    emit collectionChanged();
    emit currentChanged();
    emit recentFoldersChanged();
}

void Viewer::setLoading(bool loading)
{
    if (loading == m_loading)
        return;
    m_loading = loading;
    emit loadingChanged();
}

void Viewer::setError(const QString &error)
{
    if (error == m_error)
        return;
    m_error = error;
    emit errorChanged();
}

QRectF Viewer::fit(const QSizeF &size, qreal width, qreal height) const
{
    const pv_rect rect = pv_view_fit({size.width(), size.height()}, {width, height, m_settings->mediaSize()});
    return QRectF(qRound(rect.x), qRound(rect.y), qRound(rect.width), qRound(rect.height));
}

// The file manager selects the file. Where none offers that, the folder
// opens instead.
void Viewer::showInFolder(const QString &id)
{
    const QUrl url = fileUrl(mediaPath(m_collection, id));
    QDBusMessage message = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("/org/freedesktop/FileManager1"),
        QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("ShowItems"));
    message.setArguments({QStringList(QString::fromUtf8(url.toEncoded())), QString()});
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [url, watcher] {
        if (watcher->isError())
            QDesktopServices::openUrl(url.adjusted(QUrl::RemoveFilename));
        watcher->deleteLater();
    });
}

void Viewer::copyImage(const QString &id)
{
    m_pool.start([this, path = mediaPath(m_collection, id)] {
        pv_image *image = nullptr;
        const int status = pv_image_decode(path.constData(), &image);
        const QImage picture = status == PV_OK ? holdImage(image) : QImage();
        QMetaObject::invokeMethod(
            this,
            [this, picture, path] {
                if (picture.isNull())
                    setError(tr("“%1” could not be copied.").arg(fileName(path.constData())));
                else
                    QGuiApplication::clipboard()->setImage(picture);
            },
            Qt::QueuedConnection);
    });
}

// Pastes as a file in file managers and chat apps.
void Viewer::copyFile(const QString &id)
{
    const QUrl url = fileUrl(mediaPath(m_collection, id));
    auto *data = new QMimeData;
    data->setUrls({url});
    data->setData(QStringLiteral("x-special/gnome-copied-files"), "copy\n" + url.toEncoded());
    QGuiApplication::clipboard()->setMimeData(data);
}

void Viewer::copyPath(const QString &id)
{
    QGuiApplication::clipboard()->setText(QFile::decodeName(mediaPath(m_collection, id)));
}
