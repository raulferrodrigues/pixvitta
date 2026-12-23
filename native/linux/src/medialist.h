#pragma once

#include "corehandles.h"

#include <QAbstractListModel>
#include <QtQml/qqmlregistration.h>

// The files of the open collection, for the filmstrip.
class MediaList : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Use Viewer.files")

public:
    enum Role { MediaIdRole = Qt::UserRole + 1, NameRole, SourceRole, IsVideoRole };

    using QAbstractListModel::QAbstractListModel;

    void setCollection(const CollectionHandle &collection);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

private:
    CollectionHandle m_collection;
};
