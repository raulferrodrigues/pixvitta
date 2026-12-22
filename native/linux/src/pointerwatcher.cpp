#include "pointerwatcher.h"

#include <QCoreApplication>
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
        m_taps = true;
        emit touched(static_cast<QTouchEvent *>(event)->points().constFirst().scenePosition());
    } else if (event->type() == QEvent::TouchEnd) {
        emit lifted();
        if (!m_taps) {
            // Whatever was pressed lets go without a click.
            QTouchEvent cancel(QEvent::TouchCancel, static_cast<QTouchEvent *>(event)->pointingDevice());
            QCoreApplication::sendEvent(m_window, &cancel);
            event->accept();
            return true;
        }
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
