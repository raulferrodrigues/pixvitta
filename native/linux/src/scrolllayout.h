#pragma once

#include "corehandles.h"

#include <QAbstractListModel>
#include <QHash>
#include <QRectF>
#include <QtQml/qqmlregistration.h>

// The continuous view of the open collection: where each file is in one long
// column, as the core lays it out, and how far it is scrolled. Its rows are
// only the files on or near the screen.
//
// Files change height as their sizes become known, and all of them when the
// column does. What is on screen then stays in place: `y` moves along.
class ScrollLayout : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(qreal viewWidth READ viewWidth WRITE setViewWidth NOTIFY viewChanged)
    Q_PROPERTY(qreal viewHeight READ viewHeight WRITE setViewHeight NOTIFY viewChanged)
    // How much of the view's width the column takes, up to 1.
    Q_PROPERTY(qreal column READ column NOTIFY viewChanged)
    // How far the view is scrolled, and the furthest it goes.
    Q_PROPERTY(qreal y READ y NOTIFY yChanged)
    Q_PROPERTY(qreal maxY READ maxY NOTIFY laidOut)
    // The file being looked at.
    Q_PROPERTY(int current READ current NOTIFY currentChanged)
    // Where that file is, from the top of the column.
    Q_PROPERTY(QRectF currentRect READ currentRect NOTIFY currentRectChanged)

public:
    enum Role { IndexRole = Qt::UserRole + 1, MediaIdRole, NameRole, IsVideoRole, RectRole };

    explicit ScrollLayout(QObject *parent = nullptr);
    ~ScrollLayout() override;

    qreal viewWidth() const { return m_viewWidth; }
    void setViewWidth(qreal width);
    qreal viewHeight() const { return m_viewHeight; }
    void setViewHeight(qreal height);
    qreal column() const { return m_column; }
    qreal y() const { return m_y; }
    qreal maxY() const;
    int current() const { return m_current; }
    QRectF currentRect() const { return rectOf(m_current); }

    // Scrolls so that a file is at the top of the view, and makes it the
    // current one until the user scrolls.
    Q_INVOKABLE void goTo(int index);
    // Makes a file on screen the current one where it is, until the user
    // scrolls.
    Q_INVOKABLE void lookAt(int index);
    // Scrolls as the user asks, to either end for an infinite `y`; the current
    // file follows.
    Q_INVOKABLE void scrollTo(qreal y);
    // Makes the column wider by keyboard steps, or narrower.
    Q_INVOKABLE void widen(int steps);
    // The same by a wheel turn, or by a scroll on a touchpad.
    Q_INVOKABLE void wheelZoom(qreal notches);
    Q_INVOKABLE void touchpadZoom(qreal pixels);
    // The size of a file's own picture.
    Q_INVOKABLE void setItemSize(int index, const QSizeF &size);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

signals:
    void viewChanged();
    void yChanged();
    void currentChanged();
    void currentRectChanged();
    // The files have moved, and `y` with them by `shift`.
    void laidOut(qreal shift);

private:
    void readCollection();
    void readView();
    void setColumn(qreal column);
    // Every change to the layout goes between these two.
    void holdPlace();
    void restorePlace();
    void setY(qreal y);
    void setCurrent(int index);
    void updateRows();
    QRectF rectOf(int index) const;
    qreal topOf(int index) const;
    int count() const { return int(pv_collection_count(m_collection.get())); }

    CollectionHandle m_collection;
    pv_scroll *m_scroll;
    qreal m_viewWidth = 0;
    qreal m_viewHeight = 0;
    qreal m_column = 1;
    int m_mediaSize = 0;
    qreal m_y = 0;
    int m_current = 0;
    // The current file was gone to, and stays at the top of the view.
    bool m_pinned = true;
    // Sizes by media id, for when the folder is read again.
    QHash<QString, QSizeF> m_sizes;
    // The file at the top of the view and the part of it above, while the
    // layout changes.
    bool m_holding = false;
    pv_scroll_place m_held{};
    // The files that are rows: from the first, up to but not the end.
    int m_first = 0;
    int m_end = 0;
};
