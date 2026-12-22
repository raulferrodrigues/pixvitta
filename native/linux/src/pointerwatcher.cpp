#include "pointerwatcher.h"

#include <QMouseEvent>

void PointerWatcher::setWindow(QQuickWindow *window)
{
    if (window == m_window)
        return;
    if (m_window)
        m_window->removeEventFilter(this);
    m_window = window;
    if (window)
        window->installEventFilter(this);
    emit windowChanged();
}

bool PointerWatcher::eventFilter(QObject *, QEvent *event)
{
    if (event->type() == QEvent::Leave) {
        setInside(false);
    } else if (event->type() == QEvent::MouseMove || event->type() == QEvent::Enter) {
        // Qt also reports a pointer that hasn't moved.
        const QPointF position = static_cast<QSinglePointEvent *>(event)->position();
        const bool changed = position != m_position;
        m_position = position;
        setInside(true);
        if (changed)
            emit moved();
    } else if (event->type() == QEvent::TouchBegin) {
        emit touched();
    } else if (event->type() == QEvent::TouchEnd) {
        emit lifted();
    }
    return false;
}

void PointerWatcher::setInside(bool inside)
{
    if (inside == m_inside)
        return;
    m_inside = inside;
    emit insideChanged();
}
