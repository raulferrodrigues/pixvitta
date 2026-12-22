#include "medialist.h"

#include <QFile>
#include <QFileInfo>

void MediaList::setFolder(const FolderHandle &folder)
{
    beginResetModel();
    m_folder = folder;
    endResetModel();
}

int MediaList::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(pv_folder_count(m_folder.get()));
}

QVariant MediaList::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= rowCount())
        return {};
    switch (role) {
    case MediaIdRole:
        return mediaId(m_folder, index.row());
    case NameRole:
        return QFileInfo(QFile::decodeName(pv_folder_path(m_folder.get(), size_t(index.row())))).fileName();
    case IsVideoRole:
        return pv_folder_listed_kind(m_folder.get(), size_t(index.row())) == PV_MEDIA_VIDEO;
    }
    return {};
}

QHash<int, QByteArray> MediaList::roleNames() const
{
    return {{MediaIdRole, "mediaId"}, {NameRole, "name"}, {IsVideoRole, "isVideo"}};
}
