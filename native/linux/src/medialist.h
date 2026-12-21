#pragma once

#include "corehandles.h"

#include <QAbstractListModel>
#include <QtQml/qqmlregistration.h>

// The files of the open folder, for the filmstrip.
class MediaList : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Use Viewer.files")

public:
    enum Role { MediaIdRole = Qt::UserRole + 1, NameRole, IsVideoRole };

    using QAbstractListModel::QAbstractListModel;

    void setFolder(const FolderHandle &folder);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

private:
    FolderHandle m_folder;
};
