#pragma once

#include <pixvitta.h>

#include <QByteArray>
#include <QImage>
#include <QString>

#include <memory>

// An open folder, shared by everything that shows it and any thread reading
// from it.
using FolderHandle = std::shared_ptr<pv_folder>;

inline FolderHandle holdFolder(pv_folder *folder)
{
    return FolderHandle(folder, pv_folder_release);
}

// Names a version of a file in QML: the path's bytes in hex, then its stamp.
// Linux paths are bytes, not text, so this survives names that aren't valid
// UTF-8, and anything kept under an id is not used for a file that changed.
// Empty if there is no such entry.
inline QString mediaId(const FolderHandle &folder, int index)
{
    const char *path = index < 0 ? nullptr : pv_folder_path(folder.get(), size_t(index));
    if (!path)
        return QString();
    return QString::fromLatin1(QByteArray(path).toHex() + '.'
                               + QByteArray::number(qulonglong(pv_folder_stamp(folder.get(), size_t(index))), 16));
}

inline QByteArray pathFromId(const QString &id)
{
    return QByteArray::fromHex(id.section(QLatin1Char('.'), 0, 0).toLatin1());
}

// No copy: the QImage reads the core's buffer and hands it back to the core
// once Qt is done with it.
inline QImage holdImage(pv_image *image)
{
    return QImage(
        image->pixels, int(image->width), int(image->height), qsizetype(image->stride),
        QImage::Format_RGBA8888, [](void *info) { pv_image_release(static_cast<pv_image *>(info)); }, image);
}
