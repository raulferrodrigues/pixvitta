#pragma once

#include "corehandles.h"

#include <QAbstractListModel>
#include <QtQml/qqmlregistration.h>

// What is being saved from the web, oldest first. A download that ended goes
// after a moment.
class Downloads : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Use Viewer.downloads")
    Q_PROPERTY(int count READ count NOTIFY changed)
    // A whole collection is being saved.
    Q_PROPERTY(bool wholeCollection READ wholeCollection NOTIFY changed)
    // Changes with everything here, for bindings to name.
    Q_PROPERTY(int revision READ revision NOTIFY changed)

public:
    enum State {
        None = 0,
        Queued = PV_DOWNLOAD_QUEUED,
        Active = PV_DOWNLOAD_ACTIVE,
        Complete = PV_DOWNLOAD_COMPLETE,
        Failed = PV_DOWNLOAD_FAILED,
    };
    Q_ENUM(State)
    enum Role { MediaIdRole = Qt::UserRole + 1, NameRole, StateRole };

    using QAbstractListModel::QAbstractListModel;

    // Takes over how things are now.
    void update(const pv_library *library);

    int count() const { return m_ids.size(); }
    bool wholeCollection() const { return m_wholeCollection; }
    int revision() const { return m_revision; }
    // What is being saved, for the thumbnails.
    CollectionHandle items() const;
    // How the newest download of an item is doing. A binding that also passes
    // the revision follows it.
    Q_INVOKABLE int stateOf(const QString &mediaId, int revision) const;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

signals:
    void changed();

private:
    std::shared_ptr<pv_downloads> m_downloads;
    // Of the downloads, by row.
    QList<uint64_t> m_ids;
    bool m_wholeCollection = false;
    int m_revision = 0;
};
