#include "viewer.h"

#include "keyring.h"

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
#include <QStandardPaths>

#include <utility>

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

// Whether a location is an address on the web, and not a path.
bool isAddress(const QString &location)
{
    return location.startsWith(QLatin1String("https://"), Qt::CaseInsensitive)
        || location.startsWith(QLatin1String("http://"), Qt::CaseInsensitive);
}

} // namespace

Viewer::Viewer(const QString &configDirectory, const QString &thumbnailDirectory, const QString &webDirectory,
               const QString &webLock, const QString &electronDirectory)
    : m_library(pv_library_open(QFile::encodeName(configDirectory).constData(),
                                QFile::encodeName(webDirectory).constData(), QFile::encodeName(webLock).constData(),
                                QFile::encodeName(electronDirectory).constData()))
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
            if (canSort())
                reload(true);
        }
    });
    pv_library_set_wakeup_callback(
        m_library,
        [](void *viewer) {
            QMetaObject::invokeMethod(
                static_cast<Viewer *>(viewer),
                [viewer = static_cast<Viewer *>(viewer)] {
                    viewer->m_downloads.update(viewer->m_library);
                    emit viewer->rateLimitedChanged();
                },
                Qt::QueuedConnection);
        },
        this);
}

Viewer::~Viewer()
{
    // So that no job waits for a site.
    pv_library_halt(m_library);
    cancelSignIn();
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

QVariantList Viewer::sources() const
{
    QVariantList sources;
    pv_source source;
    for (size_t index = 0; pv_collection_source(m_collection.get(), index, &source) == PV_OK; ++index) {
        const bool failed = source.error != PV_OK;
        sources.append(QVariantMap{
            {QStringLiteral("title"), QString::fromUtf8(source.title)},
            {QStringLiteral("web"), source.web},
            {QStringLiteral("origin"), QString::fromUtf8(source.origin)},
            {QStringLiteral("count"), int(source.count)},
            {QStringLiteral("problem"), !failed                            ? QString()
                                        : source.web                       ? webProblem(source.error)
                                        : source.error == PV_ERROR_NOT_FOUND ? tr("This folder no longer exists.")
                                                                           : tr("This folder could not be opened.")},
            {QStringLiteral("needsSignIn"), source.error == PV_ERROR_SIGN_IN_REQUIRED}});
    }
    return sources;
}

int Viewer::failedSources() const
{
    int failed = 0;
    pv_source source;
    for (size_t index = 0; pv_collection_source(m_collection.get(), index, &source) == PV_OK; ++index)
        failed += source.error != PV_OK;
    return failed;
}

QStringList Viewer::neighbours() const
{
    QStringList ids;
    for (const int by : {1, -1}) {
        const int index = stepped(by);
        // One from the web at the other end is more likely a wasted request.
        if (qAbs(index - m_index) > 1 && !pv_collection_path(m_collection.get(), size_t(index)))
            continue;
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
    pv_collection_select(m_collection.get(), size_t(index));
    emit currentChanged();
}

QVariantList Viewer::recents() const
{
    QList<QByteArray> open;
    pv_source source;
    for (size_t index = 0; pv_collection_source(m_collection.get(), index, &source) == PV_OK; ++index)
        open.append(source.location);
    const uint64_t openMix = pv_collection_mix(m_collection.get());

    QVariantList recents;
    pv_recent recent;
    for (size_t index = 0; pv_library_recent(m_library, index, &recent) == PV_OK; ++index) {
        const QString location = QFile::decodeName(recent.location);
        const int count = int(recent.source_count);
        recents.append(QVariantMap{
            {QStringLiteral("title"), QString::fromUtf8(recent.title)},
            {QStringLiteral("detail"), recent.mix == 0 ? location
                                                       : tr("%1 sources").arg(count) + QStringLiteral(" · ")
                                                             + QString::fromUtf8(recent.sources)},
            {QStringLiteral("location"), location},
            {QStringLiteral("web"), recent.web},
            {QStringLiteral("mix"), recent.mix == 0 ? QString() : QString::number(qulonglong(recent.mix), 16)},
            {QStringLiteral("count"), count},
            {QStringLiteral("pinned"), recent.pinned},
            {QStringLiteral("open"), recent.mix == 0 ? open.contains(recent.location) : recent.mix == openMix}});
    }
    return recents;
}

QUrl Viewer::folderToBrowse() const
{
    QByteArray folder;
    pv_source source;
    for (size_t index = 0; pv_collection_source(m_collection.get(), index, &source) == PV_OK; ++index)
        folder = source.web ? folder : QByteArray(source.location);
    pv_recent recent;
    for (size_t index = 0; folder.isEmpty() && pv_library_recent(m_library, index, &recent) == PV_OK; ++index)
        folder = recent.web ? QByteArray() : QByteArray(recent.location);
    const QString parent = folder.isEmpty() ? QString() : QFileInfo(QFile::decodeName(folder)).path();
    return QUrl::fromLocalFile(QFileInfo::exists(parent) ? parent : QDir::homePath());
}

void Viewer::minimize(QWindow *window) const
{
    window->setWindowStates(window->windowStates() | Qt::WindowMinimized);
}

void Viewer::setFullscreen(QWindow *window, bool fullscreen) const
{
    // Not when the window manager did it: that may have done more by now, which
    // this would undo.
    if (window->windowStates().testFlag(Qt::WindowFullScreen) != fullscreen)
        window->setWindowStates(window->windowStates() ^ Qt::WindowFullScreen);
}

void Viewer::forgetRecent(int index)
{
    pv_library_forget_recent(m_library, size_t(index));
    recentsEdited();
}

void Viewer::pinMix(const QString &mix, bool pinned)
{
    pv_library_pin_mix(m_library, mix.toULongLong(nullptr, 16), pinned);
    recentsEdited();
}

void Viewer::renameMix(const QString &mix, const QString &name)
{
    pv_library_rename_mix(m_library, mix.toULongLong(nullptr, 16), name.toUtf8().constData());
    recentsEdited();
}

void Viewer::recentsEdited()
{
    m_saveTimer.start();
    emit recentsChanged();
}

Viewer::Request Viewer::requestFor(const QByteArray &location)
{
    Request request;
    request.web = isAddress(QString::fromUtf8(location));
    request.name = request.web ? QString::fromUtf8(location) : fileName(location.constData());
    return request;
}

// Runs `load` on a worker thread and shows the collection it gives, unless
// another load has started by then.
void Viewer::load(const Request &request, const Load &load)
{
    const int id = ++m_loads;
    m_opening.clear();
    if (!request.again)
        m_addNext = nullptr;
    setLoading(true);
    if (!request.quiet)
        setNotice(QString());
    m_pool.start([this, id, request, load, session = m_sessions] {
        pv_collection *result = nullptr;
        const int status = load(&result);
        const CollectionHandle collection = status == PV_OK ? holdCollection(result) : nullptr;
        // The destructor waits for the pool, so the viewer is still here.
        QMetaObject::invokeMethod(
            this,
            [this, id, request, load, session, status, collection] {
                if (id != m_loads)
                    return;
                // Something else is open now, or this was done with the latest
                // sign-in. An account the site didn't take wouldn't get the
                // open collection either.
                if ((collection && !request.again)
                    || (session == m_sessions && (request.refreshes || status == PV_ERROR_SIGN_IN_REQUIRED)))
                    m_outdated = false;
                loaded(request, load, status, collection);
                // What the user asked for and didn't get is still said then.
                if (m_outdated)
                    reload(false, !collection && !request.refreshes);
                else if (const auto add = std::exchange(m_addNext, nullptr))
                    add();
                if (std::exchange(m_listAgain, false) && canSort())
                    reload(true);
            },
            Qt::QueuedConnection);
    });
}

void Viewer::open(const QByteArray &location)
{
    // Asked for twice in a row, such as with a double click, it loads once.
    if (location.isEmpty() || (m_loading && location == m_opening))
        return;
    load(requestFor(location), [library = m_library, location](pv_collection **out) {
        return pv_library_load(library, location.constData(), out);
    });
    m_opening = location;
}

void Viewer::open(const QList<QByteArray> &locations)
{
    const QByteArray opening = locations.join('\n');
    if (locations.isEmpty() || (m_loading && opening == m_opening))
        return;
    load(requestFor(locations.first()), [library = m_library, locations](pv_collection **out) {
        const int first = pv_library_load(library, locations.first().constData(), out);
        for (int next = 1; *out == nullptr && next < locations.size(); ++next)
            pv_library_load(library, locations[next].constData(), out);
        return *out ? int(PV_OK) : first;
    });
    m_opening = opening;
}

void Viewer::openMix(uint64_t mix, const QString &title)
{
    const QByteArray opening = "mix " + QByteArray::number(qulonglong(mix));
    if (m_loading && opening == m_opening)
        return;
    Request request;
    request.name = title;
    request.mix = true;
    load(request, [library = m_library, mix](pv_collection **out) { return pv_library_load_mix(library, mix, out); });
    m_opening = opening;
}

void Viewer::replacing(std::function<void()> open)
{
    const size_t count = pv_collection_source_count(m_collection.get());
    if (count < 2)
        return open();
    const uint64_t mix = pv_collection_mix(m_collection.get());
    bool saved = false;
    pv_recent recent;
    for (size_t index = 0; pv_library_recent(m_library, index, &recent) == PV_OK; ++index)
        saved = saved || recent.mix == mix;
    m_replacement = std::move(open);
    emit replaceWanted(title(), int(count), saved);
}

void Viewer::replace()
{
    if (const auto open = std::exchange(m_replacement, nullptr))
        open();
}

void Viewer::openAddress(const QString &address)
{
    const QString trimmed = address.trimmed();
    if (isAddress(trimmed))
        replacing([this, trimmed] { open(trimmed.toUtf8()); });
    else if (!trimmed.isEmpty())
        setError(webProblem(PV_ERROR_INVALID_LOCATION));
}

void Viewer::openUrl(const QUrl &url)
{
    replacing([this, url] { open(QFile::encodeName(url.toLocalFile())); });
}

void Viewer::openRecent(int index)
{
    pv_recent recent;
    if (index < 0 || pv_library_recent(m_library, size_t(index), &recent) != PV_OK)
        return;
    if (recent.mix != 0)
        replacing([this, mix = recent.mix, title = QString::fromUtf8(recent.title)] { openMix(mix, title); });
    else
        replacing([this, location = QByteArray(recent.location)] { open(location); });
}

void Viewer::add(const QByteArray &location)
{
    if (location.isEmpty())
        return;
    // One at a time, as it adds to what is open now.
    if (m_loading && m_collection) {
        setError(QString());
        setNotice(tr("“%1” was not added, as something else was still loading. Add it again.")
                      .arg(requestFor(location).name));
        return;
    }
    startAdding(location);
}

void Viewer::startAdding(const QByteArray &location)
{
    Request request = requestFor(location);
    request.adds = location;
    request.again = opened();
    load(request, [library = m_library, collection = m_collection, index = m_index, location](pv_collection **out) {
        return collection ? pv_library_add(library, collection.get(), size_t(index), location.constData(), out)
                          : pv_library_load(library, location.constData(), out);
    });
}

void Viewer::addLocation(const QString &location)
{
    const QString trimmed = location.trimmed();
    if (isAddress(trimmed))
        add(trimmed.toUtf8());
    else if (QDir::isAbsolutePath(trimmed))
        add(QFile::encodeName(trimmed));
    else if (!trimmed.isEmpty())
        setError(tr("Enter an address, or the whole path of a folder."));
}

void Viewer::addUrl(const QUrl &url)
{
    add(QFile::encodeName(url.toLocalFile()));
}

void Viewer::addRecent(int index)
{
    pv_recent recent;
    if (index >= 0 && pv_library_recent(m_library, size_t(index), &recent) == PV_OK && recent.mix == 0)
        add(recent.location);
}

void Viewer::removeSource(int source)
{
    if (m_loading)
        return;
    if (pv_collection *rest = pv_collection_without(m_collection.get(), size_t(source), size_t(m_index))) {
        const CollectionHandle collection = holdCollection(rest);
        // What was said, and what signing in would try again, was about the
        // collection as it was.
        setError(QString());
        setNotice(QString());
        show(collection, int(pv_collection_selected(rest)));
    }
}

void Viewer::openOrigin() const
{
    if (pv_collection_origin(m_collection.get()))
        QDesktopServices::openUrl(QUrl(QString::fromUtf8(pv_collection_location(m_collection.get()))));
}

void Viewer::openForums() const
{
    QDesktopServices::openUrl(QUrl(QStringLiteral("https://forums.e-hentai.org/")));
}

bool Viewer::signIn(const QString &memberId, const QString &passHash)
{
    cancelSignIn();
    const int status = pv_library_sign_in(m_library, memberId.toUtf8().constData(), passHash.toUtf8().constData());
    if (status == PV_OK)
        signedInNow();
    return status == PV_OK;
}

void Viewer::signedInNow()
{
    emit signedInChanged();
    ++m_sessions;
    pv_source source;
    for (size_t index = 0; pv_collection_source(m_collection.get(), index, &source) == PV_OK; ++index)
        m_outdated = m_outdated || QByteArray(source.location).startsWith("https://exhentai.org/");
    if (m_signInNeeded)
        m_refused();
    dismissError();
    if (m_outdated)
        refresh();
}

void Viewer::findBrowsers()
{
    m_browsers = std::shared_ptr<pv_browsers>(pv_browsers_find(), pv_browsers_release);
    emit browsersChanged();
}

QStringList Viewer::browsers() const
{
    QStringList names;
    for (size_t index = 0; index < pv_browsers_count(m_browsers.get()); ++index)
        names.append(QString::fromUtf8(pv_browsers_name(m_browsers.get(), index)));
    return names;
}

void Viewer::signInFrom(int browser)
{
    if (m_signingIn)
        return;
    m_signingIn = true;
    emit signingInChanged();
    const QString name = browsers().value(browser);
    const int id = ++m_signIns;
    m_pool.start([this, id, browsers = m_browsers, browser, name] {
        int status = pv_library_sign_in_from(m_library, browsers.get(), size_t(browser), nullptr, 0);
        if (status == PV_ERROR_LOCKED) {
            const auto cancelled = [this, id] { return id != m_signIns; };
            const QList<QByteArray> found = browserPasswords(cancelled);
            QList<const char *> passwords;
            for (const QByteArray &password : found)
                passwords.append(password.constData());
            if (!cancelled())
                status = pv_library_sign_in_from(m_library, browsers.get(), size_t(browser), passwords.constData(),
                                                 size_t(passwords.size()));
        }
        QMetaObject::invokeMethod(
            this,
            [this, id, status, name] {
                m_signingIn = false;
                emit signingInChanged();
                if (status == PV_OK)
                    signedInNow();
                if (id != m_signIns)
                    return;
                emit signInFinished(status == PV_OK ? QString()
                                    : status == PV_ERROR_NOT_FOUND
                                        ? tr("You are not signed in to the forums in %1. If you just signed in, try again in half a minute.").arg(name)
                                    : status == PV_ERROR_LOCKED
                                        ? tr("%1 keeps its cookies locked. Paste the two below instead.").arg(name)
                                        : tr("The cookies of %1 could not be read. Paste the two below instead.").arg(name));
            },
            Qt::QueuedConnection);
    });
}

void Viewer::signOut()
{
    cancelSignIn();
    pv_library_sign_out(m_library);
    emit signedInChanged();
}

void Viewer::reload(bool onlyFolders, bool quiet)
{
    // One request after another would go out while Ctrl+R is held.
    // A new order of the files waits for what is loading.
    if (m_loading)
        m_listAgain = m_listAgain || onlyFolders;
    if (m_loading || !m_collection)
        return;
    Request request;
    request.name = title();
    request.web = pv_collection_origin(m_collection.get()) != nullptr;
    request.mix = pv_collection_source_count(m_collection.get()) > 1;
    request.again = true;
    request.refreshes = !onlyFolders;
    request.quiet = onlyFolders || quiet;
    load(request, [library = m_library, collection = m_collection, index = m_index, onlyFolders](pv_collection **out) {
        return pv_library_reload(library, collection.get(), size_t(index), onlyFolders, out);
    });
}

QString Viewer::problem(const Request &request, int status)
{
    if (request.web || status == PV_ERROR_SIGN_IN_REQUIRED)
        return webProblem(status);
    if (request.mix)
        return status == PV_ERROR_NO_MEDIA ? tr("No source of “%1” has any images or videos.").arg(request.name)
                                           : tr("No source of “%1” could be opened.").arg(request.name);
    return status == PV_ERROR_NOT_FOUND ? tr("“%1” no longer exists.").arg(request.name)
        : status == PV_ERROR_UNSUPPORTED ? tr("“%1” is not an image or a video Pixvitta can open.").arg(request.name)
                                         : tr("“%1” could not be opened.").arg(request.name);
}

QString Viewer::webProblem(int status)
{
    switch (status) {
    case PV_ERROR_INVALID_LOCATION: return tr("Enter a complete supported address.");
    case PV_ERROR_UNSUPPORTED_LOCATION: return tr("Pixvitta can’t open addresses of that site.");
    case PV_ERROR_NOT_FOUND: return tr("There is nothing at that address.");
    case PV_ERROR_RATE_LIMITED: return tr("The site asked Pixvitta to slow down. Try again shortly.");
    case PV_ERROR_SIGN_IN_REQUIRED: return tr("Sign in to open this source.");
    case PV_ERROR_INVALID_RESPONSE: return tr("The site returned an unexpected response.");
    case PV_ERROR_NO_MEDIA: return tr("There are no supported images or videos at that address.");
    case PV_ERROR_BUSY: return tr("Another Pixvitta window is using the web. Close it first.");
    default: return tr("Could not reach the site. Check your connection and try again.");
    }
}

void Viewer::loaded(const Request &request, const Load &load, int status, const CollectionHandle &collection)
{
    setLoading(false);
    if (status == PV_ERROR_ALREADY_THERE) {
        setError(QString());
        setNotice(tr("That source is already in the mix."));
        emit addFinished(true);
        return;
    }
    if (!collection) {
        // After a halt, the rate limit's own message says it all.
        if (status != PV_ERROR_HALTED) {
            m_refused = [this, request, load] {
                if (request.adds.isEmpty())
                    return request.again ? refresh() : this->load(request, load);
                // What is open first, if that has to be loaded again too.
                if (m_outdated) {
                    m_addNext = m_refused;
                    return;
                }
                // To what is open by then. A new order of the files that is
                // still loading is asked for again afterwards.
                m_listAgain = m_listAgain || m_loading;
                startAdding(request.adds);
            };
            setError(problem(request, status), status == PV_ERROR_SIGN_IN_REQUIRED);
        }
        if (!request.adds.isEmpty())
            emit addFinished(false);
        return;
    }
    // Keeps up with moves made while it ran.
    const int kept = request.again ? int(pv_collection_find_same(collection.get(), m_collection.get(), size_t(m_index))) : -1;
    show(collection, kept >= 0 ? kept : int(pv_collection_selected(collection.get())));
    if (!request.quiet)
        setError(QString());
    if (!request.adds.isEmpty())
        emit addFinished(true);
}

void Viewer::show(const CollectionHandle &collection, int index)
{
    m_index = index;
    pv_collection_replace(collection.get(), m_collection.get(), size_t(index));
    m_collection = collection;
    pv_library_show(m_library, collection.get());
    m_files.setCollection(collection);
    m_settings->reload();
    m_listing = listing();
    m_saveTimer.start();
    emit collectionChanged();
    emit currentChanged();
    emit recentsChanged();
}

void Viewer::askToSignIn()
{
    // It may have been asked already, for something else to open.
    if (m_signInNeeded)
        return;
    m_refused = [this] { refresh(); };
    setError(webProblem(PV_ERROR_SIGN_IN_REQUIRED), true);
}

void Viewer::setLoading(bool loading)
{
    if (loading == m_loading)
        return;
    m_loading = loading;
    emit loadingChanged();
}

void Viewer::setError(const QString &error, bool signInNeeded)
{
    if (error.isEmpty() && m_error.isEmpty())
        return;
    m_error = error;
    m_signInNeeded = signInNeeded;
    emit errorChanged();
}

void Viewer::setNotice(const QString &notice)
{
    if (notice == m_notice)
        return;
    m_notice = notice;
    emit noticeChanged();
}

QRectF Viewer::fit(const QSizeF &size, qreal width, qreal height) const
{
    const pv_rect rect = pv_view_fit({size.width(), size.height()}, {width, height, m_settings->mediaSize()});
    return QRectF(qRound(rect.x), qRound(rect.y), qRound(rect.width), qRound(rect.height));
}

static QByteArray downloadsFolder()
{
    return QFile::encodeName(QStandardPaths::writableLocation(QStandardPaths::DownloadLocation));
}

void Viewer::download(const QString &id)
{
    const int index = findMedia(m_collection, id);
    if (index >= 0)
        pv_library_download(m_library, m_collection.get(), size_t(index), downloadsFolder().constData());
}

void Viewer::downloadAll()
{
    pv_library_download_all(m_library, m_collection.get(), downloadsFolder().constData());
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

void Viewer::copy(const QString &id, pv_part part, const Use &use)
{
    const int index = findMedia(m_collection, id);
    const QString name = itemName(m_collection, index);
    m_copied = std::make_shared<Fetch>(m_collection, index, part, [this, name, use] { copyArrived(name, use); });
    copyArrived(name, use);
}

void Viewer::copyArrived(const QString &name, const Use &use)
{
    if (!m_copied || m_copied->pending())
        return;
    const std::shared_ptr<Fetch> fetch = std::exchange(m_copied, nullptr);
    if (fetch->ready())
        use(fetch);
    else
        copyFailed(name);
}

void Viewer::copyFailed(const QString &name)
{
    setError(tr("“%1” could not be copied.").arg(name));
}

void Viewer::copyImage(const QString &id)
{
    const QString name = itemName(m_collection, findMedia(m_collection, id));
    copy(id, PV_PART_COPY, [this, name](const std::shared_ptr<Fetch> &file) {
        m_pool.start([this, file, name] {
            pv_image *image = nullptr;
            const int status = pv_image_decode(file->path(), &image);
            const QImage picture = status == PV_OK ? holdImage(image) : QImage();
            QMetaObject::invokeMethod(
                this,
                [this, picture, name] {
                    if (picture.isNull())
                        copyFailed(name);
                    else
                        QGuiApplication::clipboard()->setImage(picture);
                },
                Qt::QueuedConnection);
        });
    });
}

// Pastes as a file in file managers and chat apps.
void Viewer::copyFile(const QString &id)
{
    const QString name = itemName(m_collection, findMedia(m_collection, id));
    copy(id, PV_PART_COPY, [this, name](const std::shared_ptr<Fetch> &file) {
        const QByteArray path = file->namedPath();
        if (path.isEmpty())
            return copyFailed(name);
        const QUrl url = fileUrl(path);
        auto *data = new QMimeData;
        data->setUrls({url});
        data->setData(QStringLiteral("x-special/gnome-copied-files"), "copy\n" + url.toEncoded());
        QGuiApplication::clipboard()->setMimeData(data);
    });
}

void Viewer::copyPath(const QString &id)
{
    QGuiApplication::clipboard()->setText(QFile::decodeName(mediaPath(m_collection, id)));
}

void Viewer::copyLink(const QString &id)
{
    copy(id, PV_PART_LINK, [](const std::shared_ptr<Fetch> &link) {
        QGuiApplication::clipboard()->setText(QString::fromUtf8(link->path()));
    });
}
