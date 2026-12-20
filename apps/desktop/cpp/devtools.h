// SPDX-License-Identifier: GPL-3.0-or-later
// Development helpers used by `pim --selftest`.
#pragma once

#include <QObject>
#include <QQuickWindow>
#include <QString>
#include <QtQml/qqmlregistration.h>

class DevTools : public QObject
{
    Q_OBJECT
    QML_ELEMENT

public:
    explicit DevTools(QObject *parent = nullptr)
        : QObject(parent)
    {
    }
    /// Saves a screenshot of the whole window (drawer, toolbars, dialogs).
    Q_INVOKABLE bool grabWindow(QQuickWindow *window, const QString &path)
    {
        return window && window->grabWindow().save(path);
    }
};
