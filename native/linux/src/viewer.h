#pragma once

#include "corehandles.h"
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

class QJSEngine;
class QQmlEngine;

// The app's state, as the `Viewer` singleton in QML: the open folder, the
// file being looked at, the settings and the recent folders. main() makes it.
//
// Folders are read on a worker thread. Only the latest one asked for opens;
// until it does, and if it fails, the one before stays.
class Viewer : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(Settings *settings READ settings CONSTANT)
    Q_PROPERTY(MediaList *files READ files CONSTANT)
    Q_PROPERTY(bool opened READ opened NOTIFY folderChanged)
    Q_PROPERTY(QString folderName READ folderName NOTIFY folderChanged)
    Q_PROPERTY(int count READ count NOTIFY folderChanged)
    // A folder is being read.
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)
    // Why the last thing asked for didn't work. Empty once dismissed or the
    // next one works.
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(int index READ index WRITE setIndex NOTIFY currentChanged)
    // The current file. The id is empty when there is none.
    Q_PROPERTY(QString currentId READ currentId NOTIFY currentChanged)
    Q_PROPERTY(QString currentName READ currentName NOTIFY currentChanged)
    Q_PROPERTY(bool currentIsVideo READ currentIsVideo NOTIFY currentChanged)
    // The images one step away, the next one first.
    Q_PROPERTY(QStringList neighbours READ neighbours NOTIFY currentChanged)
    // Newest first, each with `name` and `path` to show.
    Q_PROPERTY(QVariantList recentFolders READ recentFolders NOTIFY recentFoldersChanged)

public:
    // Keeps the library and the thumbnails in these folders.
    Viewer(const QString &configDirectory, const QString &thumbnailDirectory);
    ~Viewer() override;

    static Viewer *instance();
    static Viewer *create(QQmlEngine *, QJSEngine *);

    Settings *settings() { return m_settings; }
    MediaList *files() { return &m_files; }
    const FolderHandle &folder() const { return m_folder; }
    // Shared, for jobs that may still run while the app quits.
    std::shared_ptr<const pv_thumbnailer> thumbnailer() const { return m_thumbnailer; }
    bool opened() const { return m_folder != nullptr; }
    QString folderName() const;
    int count() const { return int(pv_folder_count(m_folder.get())); }
    bool loading() const { return m_loading; }
    QString error() const { return m_error; }
    int index() const { return m_index; }
    void setIndex(int index);
    QString currentId() const { return mediaId(m_folder, m_index); }
    QString currentName() const;
    bool currentIsVideo() const;
    QStringList neighbours() const;
    QVariantList recentFolders() const;

    // Opens a folder, or the folder a file is in, at that file.
    void open(const QByteArray &path);
    Q_INVOKABLE void openUrl(const QUrl &url) { open(QFile::encodeName(url.toLocalFile())); }
    // Where to look for another folder: next to the open or the last one.
    Q_INVOKABLE QUrl folderToBrowse() const;
    Q_INVOKABLE void openRecent(int index);
    Q_INVOKABLE void forgetRecent(int index);
    // Reads the open folder again, staying at the current file.
    Q_INVOKABLE void refresh();

    Q_INVOKABLE void next() { step(1); }
    Q_INVOKABLE void previous() { step(-1); }

    // Where media of a size is drawn in a view, on whole pixels.
    Q_INVOKABLE QRectF fit(const QSizeF &size, qreal width, qreal height) const;

    // For a file, by its media id.
    Q_INVOKABLE void showInFolder(const QString &id);
    Q_INVOKABLE void copyImage(const QString &id);
    Q_INVOKABLE void copyFile(const QString &id);
    Q_INVOKABLE void copyPath(const QString &id);

    Q_INVOKABLE void dismissError() { setError(QString()); }

signals:
    void folderChanged();
    void loadingChanged();
    void errorChanged();
    void currentChanged();
    void recentFoldersChanged();

private:
    // How the files of the open folder are listed.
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
    template<typename Read>
    void read(const QByteArray &path, Read read);
    void readDone(const FolderHandle &folder, int status, const QByteArray &path);
    int indexOf(const FolderHandle &folder, const QByteArray &path) const;
    int stepped(int by) const;
    void step(int by);
    void setLoading(bool loading);
    void setError(const QString &error);
    void save();

    pv_library *m_library;
    std::shared_ptr<const pv_thumbnailer> m_thumbnailer;
    Settings *m_settings;
    MediaList m_files;
    FolderHandle m_folder;
    Listing m_listing;
    int m_index = 0;
    // Counts the folders asked for; an older one's result is dropped.
    int m_reads = 0;
    bool m_loading = false;
    QString m_error;
    // Groups changes made close together, such as a drag on the volume.
    QTimer m_saveTimer;
    QThreadPool m_pool;
};
