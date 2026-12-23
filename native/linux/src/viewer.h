#pragma once

#include "corehandles.h"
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
#include <QtQml/qqmlregistration.h>

#include <atomic>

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
    Q_PROPERTY(bool opened READ opened NOTIFY collectionChanged)
    // What the open collection is called.
    Q_PROPERTY(QString title READ title NOTIFY collectionChanged)
    // It is from the web: its files take a while, and can't be sorted.
    Q_PROPERTY(bool web READ web NOTIFY collectionChanged)
    // The site it is from and how much is there. Empty for a folder.
    Q_PROPERTY(QString origin READ origin NOTIFY collectionChanged)
    Q_PROPERTY(int count READ count NOTIFY collectionChanged)
    // A collection is being loaded.
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)
    // Why the last thing asked for didn't work. Empty once dismissed or the
    // next one works.
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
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
    // The images one step away, the next one first.
    Q_PROPERTY(QStringList neighbours READ neighbours NOTIFY currentChanged)
    // Newest first, each with a `title`, its `location`, and whether it is from
    // the `web`.
    Q_PROPERTY(QVariantList recents READ recents NOTIFY recentsChanged)

public:
    // Keeps the library, the thumbnails and files from the web in these
    // folders.
    Viewer(const QString &configDirectory, const QString &thumbnailDirectory, const QString &webDirectory);
    ~Viewer() override;

    static Viewer *instance();
    static Viewer *create(QQmlEngine *, QJSEngine *);

    Settings *settings() { return m_settings; }
    MediaList *files() { return &m_files; }
    const CollectionHandle &collection() const { return m_collection; }
    // Shared, for jobs that may still run while the app quits.
    std::shared_ptr<const pv_thumbnailer> thumbnailer() const { return m_thumbnailer; }
    bool opened() const { return m_collection != nullptr; }
    QString title() const;
    bool web() const { return pv_collection_origin(m_collection.get()) != nullptr; }
    QString origin() const { return QString::fromUtf8(pv_collection_origin(m_collection.get())); }
    int count() const { return int(pv_collection_count(m_collection.get())); }
    bool loading() const { return m_loading; }
    QString error() const { return m_error; }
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
    QStringList neighbours() const;
    QVariantList recents() const;

    // Opens a folder, or the folder a file is in, at that file, or what is at
    // an address.
    void open(const QByteArray &location);
    // Opens what was typed or pasted as an address, and nothing else.
    Q_INVOKABLE void openAddress(const QString &address);
    // The open collection's page, in the browser.
    Q_INVOKABLE void openOrigin() const;
    // Where the account for ExHentai is, in the browser.
    Q_INVOKABLE void openForums() const;
    // Takes the values of two cookies of the forums. False if they can't be.
    Q_INVOKABLE bool signIn(const QString &memberId, const QString &passHash);
    // Takes them from a browser's files instead. Says how it went with
    // signInFinished().
    Q_INVOKABLE void signInFrom(int browser);
    // Forgets a browser that is still being asked.
    Q_INVOKABLE void cancelSignIn() { ++m_signIns; }
    Q_INVOKABLE void findBrowsers();
    Q_INVOKABLE void signOut();
    Q_INVOKABLE void openUrl(const QUrl &url) { open(QFile::encodeName(url.toLocalFile())); }
    // Where to look for another folder: next to the open or the last one.
    Q_INVOKABLE QUrl folderToBrowse() const;
    Q_INVOKABLE void openRecent(int index);
    Q_INVOKABLE void forgetRecent(int index);
    // Loads the open collection again, staying at the current item.
    Q_INVOKABLE void refresh();

    Q_INVOKABLE void next() { step(1); }
    Q_INVOKABLE void previous() { step(-1); }

    // Where media of a size is drawn in a view, on whole pixels.
    Q_INVOKABLE QRectF fit(const QSizeF &size, qreal width, qreal height) const;

    // For an item, by its media id.
    Q_INVOKABLE void copyImage(const QString &id);
    // Only for an item in a folder.
    Q_INVOKABLE void showInFolder(const QString &id);
    Q_INVOKABLE void copyFile(const QString &id);
    Q_INVOKABLE void copyPath(const QString &id);

    Q_INVOKABLE void dismissError() { setError(QString()); }
    // For when an item on screen can't be had without the account.
    void askToSignIn();

signals:
    void collectionChanged();
    void loadingChanged();
    void errorChanged();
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

    Listing listing() const;
    template<typename Load>
    void load(const QByteArray &location, Load load);
    void loaded(const CollectionHandle &collection, int status, const QByteArray &location);
    static QString webError(int status);
    void imageArrived(const QString &name);
    int stepped(int by) const;
    void step(int by);
    void setLoading(bool loading);
    void setError(const QString &error, bool signInNeeded = false);
    void save();
    void signedInNow();

    pv_library *m_library;
    std::shared_ptr<const pv_thumbnailer> m_thumbnailer;
    Settings *m_settings;
    MediaList m_files;
    CollectionHandle m_collection;
    Listing m_listing;
    int m_index = 0;
    // Counts the collections asked for; an older one's result is dropped.
    int m_loads = 0;
    // What the latest load opens. Empty for a refresh.
    QByteArray m_opening;
    // The file of an image to copy, until it arrives.
    std::shared_ptr<Fetch> m_copied;
    bool m_loading = false;
    QString m_error;
    bool m_signInNeeded = false;
    // What needs the account. Empty for the open collection.
    QByteArray m_refused;
    std::shared_ptr<pv_browsers> m_browsers;
    bool m_signingIn = false;
    // Counts the ways the user signed in, out, or changed their mind. A browser
    // that was asked before the latest is not used any more.
    std::atomic<int> m_signIns = 0;
    // Groups changes made close together, such as a drag on the volume.
    QTimer m_saveTimer;
    QThreadPool m_pool;
};
