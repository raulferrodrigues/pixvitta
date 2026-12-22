#pragma once

#include "buildinfo.h"

#include <QObject>
#include <QtQml/qqmlregistration.h>

// What this build is, as `Build` in QML.
class Build : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(QString name READ name CONSTANT)
    Q_PROPERTY(QString version READ version CONSTANT)
    Q_PROPERTY(bool nightly READ nightly CONSTANT)
    Q_PROPERTY(bool stable READ stable CONSTANT)

public:
    using QObject::QObject;

    QString name() const { return QStringLiteral(PIXVITTA_PRODUCT_NAME); }
    QString version() const { return QStringLiteral(PIXVITTA_VERSION); }
    bool nightly() const { return QLatin1String(PIXVITTA_FLAVOR) == QLatin1String("nightly"); }
    bool stable() const { return QLatin1String(PIXVITTA_FLAVOR) == QLatin1String("stable"); }
};
