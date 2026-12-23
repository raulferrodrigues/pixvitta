#pragma once

#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQuickWindow>
#include <QtQml/qqmlregistration.h>

// Where the mouse pointer is in a window, whatever items are under it. An
// item's own hover handling can miss it while an item on top is hovered.
class PointerWatcher : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    Q_PROPERTY(QPointF position READ position NOTIFY moved)
    Q_PROPERTY(bool inside READ inside NOTIFY insideChanged)
    // Whether lifting the fingers that are down can click what is under them.
    // Set it to false when they did something else, such as opening a menu. It
    // is true again at the next touch.
    Q_PROPERTY(bool taps MEMBER m_taps)

public:
    using QObject::QObject;

    QQuickWindow *window() const { return m_window; }
    void setWindow(QQuickWindow *window);
    QPointF position() const { return m_position; }
    bool inside() const { return m_inside; }

signals:
    void windowChanged();
    void moved();
    void insideChanged();
    // The first finger touches the window, and the last one leaves it. Both
    // come before the items under them hear of it.
    void touched(const QPointF &position);
    void lifted();

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    void setInside(bool inside);

    QPointer<QQuickWindow> m_window;
    QPointF m_position;
    bool m_inside = false;
    bool m_taps = true;
};
