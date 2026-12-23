#pragma once

#include <pixvitta.h>

#include <QByteArray>
#include <QImage>
#include <QString>

#include <memory>

// An open collection, shared by everything that shows it and any thread
// reading from it.
using CollectionHandle = std::shared_ptr<pv_collection>;

inline CollectionHandle holdCollection(pv_collection *collection)
{
    return CollectionHandle(collection, pv_collection_release);
}

// An item's ID as QML knows it: in hex, as JavaScript's numbers are too
// small for it. Empty if there is no such item.
inline QString mediaId(const CollectionHandle &collection, int index)
{
    const uint64_t id = index < 0 ? 0 : pv_collection_id(collection.get(), size_t(index));
    return id == 0 ? QString() : QString::number(qulonglong(id), 16);
}

// The item with an ID, or -1.
inline int findMedia(const CollectionHandle &collection, const QString &id)
{
    return int(pv_collection_find(collection.get(), id.toULongLong(nullptr, 16)));
}

inline QString itemName(const CollectionHandle &collection, int index)
{
    return index < 0 ? QString() : QString::fromUtf8(pv_collection_name(collection.get(), size_t(index)));
}

// What the source of an item is called, if there are several.
inline QString sourceTitle(const CollectionHandle &collection, int index)
{
    pv_source source;
    if (index < 0 || pv_collection_source_count(collection.get()) < 2
        || pv_collection_source(collection.get(), pv_collection_source_of(collection.get(), size_t(index)), &source) != PV_OK)
        return QString();
    return QString::fromUtf8(source.title);
}

// The path of the item with an ID. Empty if there is none, or it isn't in a
// folder.
inline QByteArray mediaPath(const CollectionHandle &collection, const QString &id)
{
    const int index = findMedia(collection, id);
    return index < 0 ? QByteArray() : QByteArray(pv_collection_path(collection.get(), size_t(index)));
}

// No copy: the QImage reads the core's buffer and hands it back to the core
// once Qt is done with it.
inline QImage holdImage(pv_image *image)
{
    return QImage(
        image->pixels, int(image->width), int(image->height), qsizetype(image->stride),
        QImage::Format_RGBA8888, [](void *info) { pv_image_release(static_cast<pv_image *>(info)); }, image);
}
