#include "settings.h"

Settings::Settings(pv_library *library, QObject *parent)
    : QObject(parent)
    , m_library(library)
{
    pv_library_settings(m_library, &m_values);
}

void Settings::reload()
{
    pv_library_settings(m_library, &m_values);
    emit changed();
}
