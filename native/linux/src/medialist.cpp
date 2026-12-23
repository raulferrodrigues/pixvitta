#include "medialist.h"

void MediaList::setCollection(const CollectionHandle &collection)
{
    beginResetModel();
    m_collection = collection;
    endResetModel();
}

int MediaList::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(pv_collection_count(m_collection.get()));
}

QVariant MediaList::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= rowCount())
        return {};
    switch (role) {
    case MediaIdRole:
        return mediaId(m_collection, index.row());
    case NameRole:
        return itemName(m_collection, index.row());
    case SourceRole:
        return sourceTitle(m_collection, index.row());
    case IsVideoRole:
        return pv_collection_listed_kind(m_collection.get(), size_t(index.row())) == PV_MEDIA_VIDEO;
    }
    return {};
}

QHash<int, QByteArray> MediaList::roleNames() const
{
    return {{MediaIdRole, "mediaId"}, {NameRole, "name"}, {SourceRole, "source"}, {IsVideoRole, "isVideo"}};
}
