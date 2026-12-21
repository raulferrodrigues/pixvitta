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

QString Viewer::folderName() const
{
    return m_folder ? fileName(pv_folder_location(m_folder.get())) : QString();
}

QString Viewer::currentName() const
{
    const char *path = pv_folder_path(m_folder.get(), size_t(m_index));
    return path ? fileName(path) : QString();
}

bool Viewer::currentIsVideo() const
{
    return pv_folder_kind(m_folder.get(), size_t(m_index)) == PV_MEDIA_VIDEO;
}

QStringList Viewer::neighbours() const
{
    QStringList ids;
    for (const int by : {1, -1}) {
        const int index = stepped(by);
        if (index != m_index && pv_folder_listed_kind(m_folder.get(), size_t(index)) == PV_MEDIA_IMAGE)
            ids.append(mediaId(m_folder, index));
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
    const char *folder = m_folder ? pv_folder_location(m_folder.get()) : pv_library_recent_path(m_library, 0);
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

// Runs `read` on a worker thread and shows the folder it gives, unless
// another read has started by then. `path` is what is being opened.
template<typename Read>
void Viewer::read(const QByteArray &path, Read read)
{
    const int id = ++m_reads;
    setLoading(true);
    m_pool.start([this, id, path, read] {
        pv_folder *result = nullptr;
        const int status = read(&result);
        const FolderHandle folder = status == PV_OK ? holdFolder(result) : nullptr;
        // The destructor waits for the pool, so the viewer is still here.
        QMetaObject::invokeMethod(
            this,
            [this, id, path, status, folder] {
                if (id == m_reads)
                    readDone(folder, status, path);
            },
            Qt::QueuedConnection);
    });
}

void Viewer::open(const QByteArray &path)
{
    if (path.isEmpty())
        return;
    read(path, [library = m_library, path](pv_folder **out) {
        return pv_library_scan(library, path.constData(), out);
    });
}

void Viewer::refresh()
{
    if (!m_folder)
        return;
    read(QByteArray(), [library = m_library, folder = m_folder, index = m_index](pv_folder **out) {
        return pv_library_rescan(library, folder.get(), size_t(index), out);
    });
}

// `path` is empty after a refresh.
void Viewer::readDone(const FolderHandle &folder, int status, const QByteArray &path)
{
    setLoading(false);
    if (!folder) {
        const QString name = path.isEmpty() ? folderName() : fileName(path.constData());
        setError(status == PV_ERROR_NOT_FOUND ? tr("“%1” no longer exists.").arg(name)
                 : status == PV_ERROR_UNSUPPORTED
                     ? tr("“%1” is not an image or a video Pixvitta can open.").arg(name)
                     : tr("“%1” could not be opened.").arg(name));
        return;
    }
    // A refresh keeps up with moves made while it ran.
    const char *current = path.isEmpty() ? pv_folder_path(m_folder.get(), size_t(m_index)) : nullptr;
    const int kept = current ? indexOf(folder, current) : -1;
    m_folder = folder;
    m_index = kept >= 0 ? kept : int(pv_folder_selected(folder.get()));
    pv_library_show(m_library, folder.get());
    m_files.setFolder(folder);
    m_settings->reload();
    m_listing = listing();
    m_saveTimer.start();
    setError(QString());
    emit folderChanged();
    emit currentChanged();
    emit recentFoldersChanged();
}

int Viewer::indexOf(const FolderHandle &folder, const QByteArray &path) const
{
    for (int index = 0; index < int(pv_folder_count(folder.get())); ++index) {
        if (path == pv_folder_path(folder.get(), size_t(index)))
            return index;
    }
    return -1;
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
    const QUrl url = fileUrl(pathFromId(id));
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
    m_pool.start([this, path = pathFromId(id)] {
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
    const QUrl url = fileUrl(pathFromId(id));
    auto *data = new QMimeData;
    data->setUrls({url});
    data->setData(QStringLiteral("x-special/gnome-copied-files"), "copy\n" + url.toEncoded());
    QGuiApplication::clipboard()->setMimeData(data);
}

void Viewer::copyPath(const QString &id)
{
    QGuiApplication::clipboard()->setText(QFile::decodeName(pathFromId(id)));
}
