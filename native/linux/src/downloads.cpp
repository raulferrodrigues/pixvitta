#include "downloads.h"

void Downloads::update(const pv_library *library)
{
    const std::shared_ptr<pv_downloads> now(pv_library_downloads(library), pv_downloads_release);
    QList<uint64_t> ids;
    while (const uint64_t id = pv_downloads_id(now.get(), size_t(ids.size())))
        ids.append(id);
    // Rows go anywhere, but only come at the end. While they do, the ones
    // that stay are read from the downloads they were in.
    for (int row = int(m_ids.size()) - 1; row >= 0; --row) {
        if (ids.contains(m_ids[row]))
            continue;
        beginRemoveRows({}, row, row);
        m_ids.removeAt(row);
        endRemoveRows();
    }
    const int kept = int(m_ids.size());
    if (kept < ids.size()) {
        beginInsertRows({}, kept, int(ids.size()) - 1);
        m_ids = ids;
        m_downloads = now;
        endInsertRows();
    }
    m_downloads = now;
    m_wholeCollection = pv_library_downloading_all(library);
    ++m_revision;
    if (kept > 0)
        emit dataChanged(index(0), index(kept - 1), {StateRole});
    emit changed();
}

CollectionHandle Downloads::items() const
{
    // Shares the downloads' lifetime, as it belongs to them.
    return CollectionHandle(m_downloads, const_cast<pv_collection *>(pv_downloads_items(m_downloads.get())));
}

int Downloads::stateOf(const QString &mediaId, int) const
{
    const int row = findMedia(items(), mediaId);
    return row < 0 ? None : pv_downloads_state(m_downloads.get(), size_t(row));
}

int Downloads::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_ids.size());
}

QVariant Downloads::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= rowCount())
        return {};
    // While rows are being removed, the downloads still have them all.
    size_t row = size_t(index.row());
    while (pv_downloads_id(m_downloads.get(), row) != m_ids[index.row()])
        ++row;
    switch (role) {
    case MediaIdRole:
        return ::mediaId(items(), int(row));
    case NameRole:
        return itemName(items(), int(row));
    case StateRole:
        return pv_downloads_state(m_downloads.get(), row);
    }
    return {};
}

QHash<int, QByteArray> Downloads::roleNames() const
{
    return {{MediaIdRole, "mediaId"}, {NameRole, "name"}, {StateRole, "state"}};
}
