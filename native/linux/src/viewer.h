#pragma once

#include "corehandles.h"
#include "downloads.h"
#include "fetch.h"
#include "medialist.h"
#include "settings.h"

#include <QFile>
#include <QObject>
#include <QRectF>
#include <QThreadPool>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <QWindow>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <functional>

class QJSEngine;
class QQmlEngine;

// The app's state, as the `Viewer` singleton in QML: the open collection, the
// item being looked at, the settings and the recent sources. main() makes it.
//
// Collections are loaded on a worker thread. Only the latest one asked for opens;
// until it does, and if it fails, the one before stays.
class Viewer : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(Settings *settings READ settings CONSTANT)
    Q_PROPERTY(MediaList *files READ files CONSTANT)
    Q_PROPERTY(Downloads *downloads READ downloads CONSTANT)
    Q_PROPERTY(bool opened READ opened NOTIFY collectionChanged)
    // What the open collection is called.
    Q_PROPERTY(QString title READ title NOTIFY collectionChanged)
    // It has files from a folder, which are in the order the settings say.
    Q_PROPERTY(bool canSort READ canSort NOTIFY collectionChanged)
    // All of it can be saved at once. Its items can be if it can't be sorted.
    Q_PROPERTY(bool canDownloadAll READ canDownloadAll NOTIFY collectionChanged)
    // The site it is from and how much is there. Empty for a folder and a mix.
    Q_PROPERTY(QString origin READ origin NOTIFY collectionChanged)
    Q_PROPERTY(int count READ count NOTIFY collectionChanged)
    // What it is made of, more than one source for a mix. Each has a `title`,
    // its `count` of items, whether it is from the `web`, its `origin` as for a
    // whole collection, and the `problem` it had the last time it was loaded.
    // That was having no account if it `needsSignIn`.
    Q_PROPERTY(QVariantList sources READ sources NOTIFY collectionChanged)
    Q_PROPERTY(int failedSources READ failedSources NOTIFY collectionChanged)
    // A collection is being loaded.
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)
    // Why the last thing asked for didn't work. Empty once dismissed or the
    // next one works.
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    // Something to say that isn't an error. Goes away as that does.
    Q_PROPERTY(QString notice READ notice NOTIFY noticeChanged)
    // The error is that the source needs an account. Signing in opens it.
    Q_PROPERTY(bool signInNeeded READ signInNeeded NOTIFY errorChanged)
    // There is an account for ExHentai.
    Q_PROPERTY(bool signedIn READ signedIn NOTIFY signedInChanged)
    // The browsers to sign in from, as of findBrowsers().
    Q_PROPERTY(QStringList browsers READ browsers NOTIFY browsersChanged)
    Q_PROPERTY(bool signingIn READ signingIn NOTIFY signingInChanged)
    // A site refused a request for coming too soon. Nothing is requested any
    // more, so the app has to be quit.
    Q_PROPERTY(bool rateLimited READ rateLimited NOTIFY rateLimitedChanged)
    Q_PROPERTY(int index READ index WRITE setIndex NOTIFY currentChanged)
    // The current file. The id is empty when there is none.
    Q_PROPERTY(QString currentId READ currentId NOTIFY currentChanged)
    Q_PROPERTY(QString currentName READ currentName NOTIFY currentChanged)
    Q_PROPERTY(bool currentIsVideo READ currentIsVideo NOTIFY currentChanged)
    // It is in a folder. One from the web takes a while.
    Q_PROPERTY(bool currentIsLocal READ currentIsLocal NOTIFY currentChanged)
    // Which source of a mix it is from. Empty if it isn't a mix.
    Q_PROPERTY(QString currentSource READ currentSource NOTIFY currentChanged)
    // The images one step away, the next one first.
    Q_PROPERTY(QStringList neighbours READ neighbours NOTIFY currentChanged)
    // Pinned mixes first, then the newest. Each has a `title`, a `detail` to
    // tell it apart, whether it is `open` or part of what is, and the ID of the
    // `mix` it is. A mix has a `count` of sources and can be `pinned`. A source
    // has its `location`, and whether it is from the `web`.
    Q_PROPERTY(QVariantList recents READ recents NOTIFY recentsChanged)

public:
    // Keeps the library, the thumbnails and files from the web in these
    // folders. `webLock` is the file that lets one app at a time use the web.
    // The first time, the library starts with what the Electron app has in
    // `electronDirectory`.
    Viewer(const QString &configDirectory, const QString &thumbnailDirectory, const QString &webDirectory,
           const QString &webLock, const QString &electronDirectory);
    ~Viewer() override;

    static Viewer *instance();
    static Viewer *create(QQmlEngine *, QJSEngine *);

    Settings *settings() { return m_settings; }
    MediaList *files() { return &m_files; }
    Downloads *downloads() { return &m_downloads; }
    const CollectionHandle &collection() const { return m_collection; }
    // Shared, for jobs that may still run while the app quits.
    std::shared_ptr<const pv_thumbnailer> thumbnailer() const { return m_thumbnailer; }
    bool opened() const { return m_collection != nullptr; }
    QString title() const;
    bool canSort() const { return pv_collection_can_sort(m_collection.get()); }
    bool canDownloadAll() const { return pv_collection_can_download_all(m_collection.get()); }
    QString origin() const { return QString::fromUtf8(pv_collection_origin(m_collection.get())); }
    int count() const { return int(pv_collection_count(m_collection.get())); }
    QVariantList sources() const;
    int failedSources() const;
    bool loading() const { return m_loading; }
    QString error() const { return m_error; }
    QString notice() const { return m_notice; }
    bool signInNeeded() const { return m_signInNeeded; }
    bool signedIn() const { return pv_library_signed_in(m_library); }
    QStringList browsers() const;
    bool signingIn() const { return m_signingIn; }
    bool rateLimited() const { return pv_library_rate_limited(m_library); }
    int index() const { return m_index; }
    void setIndex(int index);
    QString currentId() const { return mediaId(m_collection, m_index); }
    QString currentName() const { return itemName(m_collection, m_index); }
    bool currentIsVideo() const;
    bool currentIsLocal() const { return pv_collection_path(m_collection.get(), size_t(m_index)) != nullptr; }
    QString currentSource() const { return sourceTitle(m_collection, m_index); }
    QStringList neighbours() const;
    QVariantList recents() const;

    // Opens a folder, or the folder a file is in, at that file, or what is at
    // an address. For what comes from the system: it replaces a mix without
    // asking.
    void open(const QByteArray &location);
    // Opens the first of them that opens. When none does, the error is about
    // the first.
    void open(const QList<QByteArray> &locations);

    // These open something too. In place of a mix they ask first, with
    // replaceWanted(), and go on with replace().
    //
    // What was typed or pasted as an address, and nothing else.
    Q_INVOKABLE void openAddress(const QString &address);
    Q_INVOKABLE void openUrl(const QUrl &url);
    Q_INVOKABLE void openRecent(int index);
    Q_INVOKABLE void replace();

    // These add a source to the open collection, or open it if there is none,
    // and answer with addFinished().
    //
    // An address, or a whole path.
    Q_INVOKABLE void addLocation(const QString &location);
    Q_INVOKABLE void addUrl(const QUrl &url);
    Q_INVOKABLE void addRecent(int index);
    // Takes one of several sources out.
    Q_INVOKABLE void removeSource(int source);

    // Loads the open collection again, staying at the current item.
    Q_INVOKABLE void refresh() { reload(false); }

    // For the recent sources and mixes.
    Q_INVOKABLE void forgetRecent(int index);
    Q_INVOKABLE void pinMix(const QString &mix, bool pinned);
    Q_INVOKABLE void renameMix(const QString &mix, const QString &name);

    // The open collection's page, in the browser.
    Q_INVOKABLE void openOrigin() const;
    // Where the account for ExHentai is, in the browser.
    Q_INVOKABLE void openForums() const;
    // Signing in goes on with what needed it, and loads the open collection
    // again if something in it is from ExHentai.
    //
    // Takes the values of two cookies of the forums. False if they can't be.
    Q_INVOKABLE bool signIn(const QString &memberId, const QString &passHash);
    // Takes them from a browser's files instead. Says how it went with
    // signInFinished().
    Q_INVOKABLE void signInFrom(int browser);
    // Forgets a browser that is still being asked.
    Q_INVOKABLE void cancelSignIn() { ++m_signIns; }
    Q_INVOKABLE void findBrowsers();
    Q_INVOKABLE void signOut();
    // Where to look for another folder: next to the open or the last one.
    Q_INVOKABLE QUrl folderToBrowse() const;
    // Unlike showMinimized(), keeps a fullscreen window fullscreen for when it
    // comes back.
    Q_INVOKABLE void minimize(QWindow *window) const;
    // Unlike showFullScreen(), keeps a maximized window maximized for when it
    // leaves fullscreen.
    Q_INVOKABLE void setFullscreen(QWindow *window, bool fullscreen) const;

    Q_INVOKABLE void next() { step(1); }
    Q_INVOKABLE void previous() { step(-1); }

    // Where media of a size is drawn in a view, on whole pixels.
    Q_INVOKABLE QRectF fit(const QSizeF &size, qreal width, qreal height) const;

    // For an item, by its media id.
    Q_INVOKABLE bool isLocal(const QString &id) const { return !mediaPath(m_collection, id).isEmpty(); }
    Q_INVOKABLE void copyImage(const QString &id);
    Q_INVOKABLE void copyFile(const QString &id);
    // Only for an item in a folder.
    Q_INVOKABLE void showInFolder(const QString &id);
    Q_INVOKABLE void copyPath(const QString &id);
    // Only for an item from the web. It is saved in the user's Downloads folder.
    Q_INVOKABLE void download(const QString &id);
    Q_INVOKABLE void copyLink(const QString &id);

    // Saves the whole collection in a folder of its own among the downloads.
    Q_INVOKABLE void downloadAll();

    Q_INVOKABLE void dismissError() { setError(QString()); }
    // For when an item on screen can't be had without the account.
    void askToSignIn();
    Q_INVOKABLE void dismissNotice() { setNotice(QString()); }

signals:
    void collectionChanged();
    void loadingChanged();
    // Also when the same error happens again.
    void errorChanged();
    void noticeChanged();
    // Opening something would replace a mix of `count` sources. It can be
    // opened again if it is `saved`.
    void replaceWanted(const QString &title, int count, bool saved);
    // What was to be added is in the collection now, or was `there` already.
    void addFinished(bool there);
    void rateLimitedChanged();
    void signedInChanged();
    void browsersChanged();
    void signingInChanged();
    // `problem` says why not, and is empty if there is an account now.
    void signInFinished(const QString &problem);
    void currentChanged();
    void recentsChanged();

private:
    // How the files of a folder are listed.
    struct Listing
    {
        int order;
        bool reverse, hidden;
        bool operator==(const Listing &other) const
        {
            return order == other.order && reverse == other.reverse && hidden == other.hidden;
        }
    };

    // What a load is of, for when it fails.
    struct Request
    {
        // What the user calls it.
        QString name;
        bool web = false;
        bool mix = false;
        // It is the open collection, changed or as it is now, so the current
        // item stays.
        bool again = false;
        // It loads all of the open collection again, not only its folders.
        bool refreshes = false;
        // The source it adds to the open collection. Empty for anything else.
        QByteArray adds;
        // The user didn't ask for it, so what the interface says stays.
        bool quiet = false;
    };
    using Load = std::function<int(pv_collection **)>;

    Listing listing() const;
    static Request requestFor(const QByteArray &location);
    void load(const Request &request, const Load &load);
    void loaded(const Request &request, const Load &load, int status, const CollectionHandle &collection);
    // Shows a collection in place of the open one, at an item.
    void show(const CollectionHandle &collection, int index);
    void add(const QByteArray &location);
    // The same, in place of what is being loaded.
    void startAdding(const QByteArray &location);
    void openMix(uint64_t mix, const QString &title);
    void reload(bool onlyFolders, bool quiet = false);
    // Does it at once, or once the user agrees that it replaces a mix.
    void replacing(std::function<void()> open);
    static QString problem(const Request &request, int status);
    static QString webProblem(int status);
    void recentsEdited();
    // Gets an item's file or its address, and hands it to `use` when it is
    // there. Not if something else is to be copied by then.
    using Use = std::function<void(const std::shared_ptr<Fetch> &)>;
    void copy(const QString &id, pv_part part, const Use &use);
    void copyArrived(const QString &name, const Use &use);
    void copyFailed(const QString &name);
    int stepped(int by) const;
    void step(int by);
    void setLoading(bool loading);
    void setError(const QString &error, bool signInNeeded = false);
    void setNotice(const QString &notice);
    void save();
    void signedInNow();

    pv_library *m_library;
    std::shared_ptr<const pv_thumbnailer> m_thumbnailer;
    Settings *m_settings;
    MediaList m_files;
    Downloads m_downloads;
    CollectionHandle m_collection;
    Listing m_listing;
    int m_index = 0;
    // Counts the collections asked for; an older one's result is dropped.
    int m_loads = 0;
    // What the latest load opens: a location, or "mix " and its ID. Empty for a
    // refresh or an added source.
    QByteArray m_opening;
    // What is to be copied, until it arrives.
    std::shared_ptr<Fetch> m_copied;
    bool m_loading = false;
    // The settings for the order of the files changed meanwhile.
    bool m_listAgain = false;
    // Something in the open collection was opened before the user signed in,
    // and gets nothing more until it is loaded again. That waits for what is
    // loading.
    bool m_outdated = false;
    // How often the user signed in, to tell what was loading before.
    int m_sessions = 0;
    // Adds what needed the account, once that is done.
    std::function<void()> m_addNext;
    QString m_error;
    bool m_signInNeeded = false;
    // Tries again what needs the account.
    std::function<void()> m_refused;
    QString m_notice;
    // What replace() does.
    std::function<void()> m_replacement;
    std::shared_ptr<pv_browsers> m_browsers;
    bool m_signingIn = false;
    // Counts the ways the user signed in, out, or changed their mind. A browser
    // that was asked before the latest is not used any more.
    std::atomic<int> m_signIns = 0;
    // Groups changes made close together, such as a drag on the volume.
    QTimer m_saveTimer;
    QThreadPool m_pool;
};
