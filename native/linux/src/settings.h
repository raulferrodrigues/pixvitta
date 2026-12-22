#pragma once

#include <pixvitta.h>

#include <QObject>
#include <QtQml/qqmlregistration.h>

// The settings in effect, as `Viewer.settings` in QML. Setting one changes it
// in the core's library, which also decides what the open folder remembers.
class Settings : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Use Viewer.settings")
    Q_PROPERTY(int fileOrder READ fileOrder WRITE setFileOrder NOTIFY changed)
    Q_PROPERTY(int layout READ layout WRITE setLayout NOTIFY changed)
    Q_PROPERTY(int mediaSize READ mediaSize WRITE setMediaSize NOTIFY changed)
    Q_PROPERTY(int viewMode READ viewMode WRITE setViewMode NOTIFY changed)
    Q_PROPERTY(bool reverseFileOrder READ reverseFileOrder WRITE setReverseFileOrder NOTIFY changed)
    Q_PROPERTY(bool includeHidden READ includeHidden WRITE setIncludeHidden NOTIFY changed)
    Q_PROPERTY(bool wrapNavigation READ wrapNavigation WRITE setWrapNavigation NOTIFY changed)
    Q_PROPERTY(bool autoHideControls READ autoHideControls WRITE setAutoHideControls NOTIFY changed)
    Q_PROPERTY(bool glowEffects READ glowEffects WRITE setGlowEffects NOTIFY changed)
    Q_PROPERTY(bool videoControls READ videoControls WRITE setVideoControls NOTIFY changed)
    Q_PROPERTY(bool videoAutoplay READ videoAutoplay WRITE setVideoAutoplay NOTIFY changed)
    Q_PROPERTY(bool videoLoop READ videoLoop WRITE setVideoLoop NOTIFY changed)
    Q_PROPERTY(bool videoMuted READ videoMuted WRITE setVideoMuted NOTIFY changed)
    Q_PROPERTY(double videoVolume READ videoVolume WRITE setVideoVolume NOTIFY changed)
    Q_PROPERTY(int interfaceZoom READ interfaceZoom WRITE setInterfaceZoom NOTIFY changed)

public:
    enum FileOrder {
        OrderName = PV_ORDER_NAME,
        OrderKind = PV_ORDER_KIND,
        OrderLastOpened = PV_ORDER_LAST_OPENED,
        OrderDateAdded = PV_ORDER_DATE_ADDED,
        OrderDateModified = PV_ORDER_DATE_MODIFIED,
        OrderDateCreated = PV_ORDER_DATE_CREATED,
        OrderSize = PV_ORDER_SIZE,
        OrderRandom = PV_ORDER_RANDOM,
    };
    Q_ENUM(FileOrder)
    enum Layout { Classic = PV_LAYOUT_CLASSIC, Immersive = PV_LAYOUT_IMMERSIVE };
    Q_ENUM(Layout)
    enum MediaSize { NativeOrSmaller = PV_MEDIA_NATIVE_OR_SMALLER, FitWindow = PV_MEDIA_FIT_WINDOW };
    Q_ENUM(MediaSize)
    enum ViewMode { Single = PV_VIEW_SINGLE, Continuous = PV_VIEW_CONTINUOUS };
    Q_ENUM(ViewMode)

    Settings(pv_library *library, QObject *parent);

    int fileOrder() const { return m_values.file_order; }
    int layout() const { return m_values.layout; }
    int mediaSize() const { return m_values.media_size; }
    int viewMode() const { return m_values.view_mode; }
    bool reverseFileOrder() const { return m_values.reverse_file_order; }
    bool includeHidden() const { return m_values.include_hidden; }
    bool wrapNavigation() const { return m_values.wrap_navigation; }
    bool autoHideControls() const { return m_values.auto_hide_controls; }
    bool glowEffects() const { return m_values.glow_effects; }
    bool videoControls() const { return m_values.video_controls; }
    bool videoAutoplay() const { return m_values.video_autoplay; }
    bool videoLoop() const { return m_values.video_loop; }
    bool videoMuted() const { return m_values.video_muted; }
    double videoVolume() const { return m_values.video_volume; }
    int interfaceZoom() const { return m_values.interface_zoom; }

    void setFileOrder(int value) { set(&pv_settings::file_order, value); }
    void setLayout(int value) { set(&pv_settings::layout, value); }
    void setMediaSize(int value) { set(&pv_settings::media_size, value); }
    void setViewMode(int value) { set(&pv_settings::view_mode, value); }
    void setReverseFileOrder(bool value) { set(&pv_settings::reverse_file_order, value); }
    void setIncludeHidden(bool value) { set(&pv_settings::include_hidden, value); }
    void setWrapNavigation(bool value) { set(&pv_settings::wrap_navigation, value); }
    void setAutoHideControls(bool value) { set(&pv_settings::auto_hide_controls, value); }
    void setGlowEffects(bool value) { set(&pv_settings::glow_effects, value); }
    void setVideoControls(bool value) { set(&pv_settings::video_controls, value); }
    void setVideoAutoplay(bool value) { set(&pv_settings::video_autoplay, value); }
    void setVideoLoop(bool value) { set(&pv_settings::video_loop, value); }
    void setVideoMuted(bool value) { set(&pv_settings::video_muted, value); }
    void setVideoVolume(double value) { set(&pv_settings::video_volume, value); }
    void setInterfaceZoom(int value) { set(&pv_settings::interface_zoom, value); }

    // Reads the settings from the library again, after the open folder changed.
    void reload();

signals:
    void changed();
    // A setting was set here, so there is something to save.
    void edited();

private:
    template<typename T>
    void set(T pv_settings::*field, T value)
    {
        if (m_values.*field == value)
            return;
        pv_settings values = m_values;
        values.*field = value;
        pv_library_change_settings(m_library, &values);
        pv_library_settings(m_library, &m_values);
        emit changed();
        emit edited();
    }

    pv_library *m_library;
    pv_settings m_values;
};
