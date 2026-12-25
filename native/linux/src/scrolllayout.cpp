#include "scrolllayout.h"

#include "viewer.h"

namespace {

// The gap the core leaves between files, kept above one that is gone to.
constexpr qreal gap = 8;
// The file crossing this part of the view's height is the current one.
constexpr qreal currentLine = 0.4;

} // namespace

ScrollLayout::ScrollLayout(QObject *parent)
    : QAbstractListModel(parent)
    , m_scroll(pv_scroll_create(nullptr))
    , m_mediaSize(Viewer::instance()->settings()->mediaSize())
{
    connect(Viewer::instance(), &Viewer::collectionChanged, this, &ScrollLayout::readCollection);
    connect(Viewer::instance()->settings(), &Settings::changed, this, [this] {
        const int mediaSize = Viewer::instance()->settings()->mediaSize();
        if (mediaSize == m_mediaSize)
            return;
        m_mediaSize = mediaSize;
        readView();
    });
    readCollection();
}

ScrollLayout::~ScrollLayout()
{
    pv_scroll_release(m_scroll);
}

// Starts at the viewer's current file.
void ScrollLayout::readCollection()
{
    beginResetModel();
    m_first = m_end = 0;
    m_collection = Viewer::instance()->collection();
    endResetModel();
    pv_scroll_release(m_scroll);
    m_scroll = pv_scroll_create(m_collection.get());
    pv_scroll_set_view(m_scroll, m_viewWidth, m_column, m_mediaSize);
    QHash<QString, QSizeF> sizes;
    for (int index = 0; !m_sizes.isEmpty() && index < count(); ++index) {
        const QString id = mediaId(m_collection, index);
        const auto size = m_sizes.constFind(id);
        if (size == m_sizes.constEnd())
            continue;
        sizes.insert(id, *size);
        pv_scroll_set_item_size(m_scroll, size_t(index), {size->width(), size->height()});
    }
    m_sizes = sizes;
    m_holding = false;
    m_pinned = true;
    m_current = Viewer::instance()->index();
    m_y = qBound(0.0, topOf(m_current), maxY());
    updateRows();
    emit currentChanged();
    emit laidOut(0);
    emit yChanged();
    emit currentRectChanged();
}

void ScrollLayout::readView()
{
    holdPlace();
    pv_scroll_set_view(m_scroll, m_viewWidth, m_column, m_mediaSize);
    restorePlace();
}

void ScrollLayout::setViewWidth(qreal width)
{
    if (width == m_viewWidth)
        return;
    m_viewWidth = width;
    readView();
    emit viewChanged();
}

void ScrollLayout::setViewHeight(qreal height)
{
    if (height == m_viewHeight)
        return;
    holdPlace();
    m_viewHeight = height;
    restorePlace();
    emit viewChanged();
}

void ScrollLayout::widen(int steps)
{
    setColumn(pv_scroll_step_column(m_column, steps));
}

void ScrollLayout::wheelZoom(qreal notches)
{
    setColumn(pv_scroll_zoom_column(m_column, pv_view_wheel_zoom_factor(notches)));
}

void ScrollLayout::touchpadZoom(qreal pixels)
{
    setColumn(pv_scroll_zoom_column(m_column, pv_view_touchpad_zoom_factor(pixels)));
}

void ScrollLayout::setColumn(qreal column)
{
    if (column == m_column)
        return;
    m_column = column;
    readView();
    emit viewChanged();
}

// Sizes tend to arrive together, so the layout settles once for all of them.
void ScrollLayout::setItemSize(int index, const QSizeF &size)
{
    if (size.isEmpty() || index < 0 || index >= count())
        return;
    QSizeF &known = m_sizes[mediaId(m_collection, index)];
    if (known == size)
        return;
    known = size;
    if (!m_holding) {
        holdPlace();
        QMetaObject::invokeMethod(this, &ScrollLayout::restorePlace, Qt::QueuedConnection);
    }
    pv_scroll_set_item_size(m_scroll, size_t(index), {size.width(), size.height()});
}

void ScrollLayout::holdPlace()
{
    if (m_holding)
        return;
    m_holding = true;
    m_held = pv_scroll_hold(m_scroll, m_y, m_viewHeight, size_t(m_current));
}

void ScrollLayout::restorePlace()
{
    if (!m_holding)
        return;
    m_holding = false;
    const qreal y = m_pinned ? topOf(m_current) : pv_scroll_held(m_scroll, m_held);
    const qreal before = m_y;
    m_y = qBound(0.0, y, maxY());
    updateRows();
    if (m_end > m_first)
        emit dataChanged(index(0), index(rowCount() - 1), {RectRole});
    emit laidOut(m_y - before);
    if (m_y != before)
        emit yChanged();
    emit currentRectChanged();
}

qreal ScrollLayout::maxY() const
{
    return qMax(0.0, pv_scroll_height(m_scroll) - m_viewHeight);
}

QRectF ScrollLayout::rectOf(int index) const
{
    const pv_rect rect = pv_scroll_item(m_scroll, size_t(index));
    return QRectF(rect.x, rect.y, rect.width, rect.height);
}

qreal ScrollLayout::topOf(int index) const
{
    return rectOf(index).top() - gap;
}

void ScrollLayout::setY(qreal y)
{
    // Lays out first if sizes are waiting, so `y` means the new layout.
    restorePlace();
    y = qBound(0.0, y, maxY());
    if (y == m_y)
        return;
    m_y = y;
    updateRows();
    emit yChanged();
}

void ScrollLayout::setCurrent(int index)
{
    if (index == m_current)
        return;
    m_current = index;
    emit currentChanged();
    emit currentRectChanged();
}

void ScrollLayout::goTo(int index)
{
    if (index < 0 || index >= count())
        return;
    m_pinned = true;
    setCurrent(index);
    setY(topOf(index));
}

void ScrollLayout::lookAt(int index)
{
    if (index < 0 || index >= count())
        return;
    m_pinned = false;
    setCurrent(index);
}

void ScrollLayout::scrollTo(qreal y)
{
    // `y` is from the layout on screen. If sizes are waiting, the files move
    // first and it moves along, but the ends stay the ends.
    const bool toEnd = y <= 0 || y == maxY();
    const qreal shown = m_y;
    restorePlace();
    if (!toEnd)
        y += m_y - shown;
    const qreal before = m_y;
    setY(y);
    // Pushing against either end doesn't choose another file.
    if (m_y == before)
        return;
    m_pinned = false;
    setCurrent(m_y <= 0            ? 0
                   : m_y >= maxY() ? count() - 1
                                   : int(pv_scroll_item_at(m_scroll, m_y + m_viewHeight * currentLine)));
}

// The files on screen, and those within a screen of it either way.
void ScrollLayout::updateRows()
{
    int first = 0;
    int end = 0;
    if (count() > 0 && m_viewWidth > 0 && m_viewHeight > 0) {
        first = int(pv_scroll_item_at(m_scroll, m_y - m_viewHeight));
        end = int(pv_scroll_item_at(m_scroll, m_y + 2 * m_viewHeight)) + 1;
    }
    if (first >= m_end || end <= m_first) {
        beginResetModel();
        m_first = first;
        m_end = end;
        endResetModel();
        return;
    }
    if (first > m_first) {
        beginRemoveRows({}, 0, first - m_first - 1);
        m_first = first;
        endRemoveRows();
    } else if (first < m_first) {
        beginInsertRows({}, 0, m_first - first - 1);
        m_first = first;
        endInsertRows();
    }
    if (end < m_end) {
        beginRemoveRows({}, end - m_first, m_end - m_first - 1);
        m_end = end;
        endRemoveRows();
    } else if (end > m_end) {
        beginInsertRows({}, m_end - m_first, end - m_first - 1);
        m_end = end;
        endInsertRows();
    }
}

int ScrollLayout::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_end - m_first;
}

QVariant ScrollLayout::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= rowCount())
        return {};
    const int item = m_first + index.row();
    switch (role) {
    case IndexRole:
        return item;
    case MediaIdRole:
        return mediaId(m_collection, item);
    case NameRole:
        return itemName(m_collection, item);
    case IsVideoRole:
        return pv_collection_kind(m_collection.get(), size_t(item)) == PV_MEDIA_VIDEO;
    case RectRole:
        return rectOf(item);
    }
    return {};
}

QHash<int, QByteArray> ScrollLayout::roleNames() const
{
    return {{IndexRole, "itemIndex"},
            {MediaIdRole, "mediaId"},
            {NameRole, "name"},
            {IsVideoRole, "isVideo"},
            {RectRole, "rect"}};
}
