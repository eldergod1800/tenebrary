// SPDX-License-Identifier: GPL-3.0-or-later
// Desktop notifications through the freedesktop notification service
// (Plasma, GNOME, …) over D-Bus.
#pragma once

#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusReply>
#include <QObject>
#include <QString>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

class Notifier : public QObject
{
    Q_OBJECT
    QML_ELEMENT

public:
    explicit Notifier(QObject *parent = nullptr)
        : QObject(parent)
    {
        QDBusConnection::sessionBus().connect(QStringLiteral("org.freedesktop.Notifications"),
                                              QStringLiteral("/org/freedesktop/Notifications"),
                                              QStringLiteral("org.freedesktop.Notifications"),
                                              QStringLiteral("ActionInvoked"), this,
                                              SLOT(onActionInvoked(uint, QString)));
    }

    /// Shows a notification; `key` comes back in activated() when the user
    /// clicks it. Returns false when no notification service is running.
    Q_INVOKABLE bool notify(const QString &title, const QString &body, const QString &key)
    {
        QDBusInterface iface(QStringLiteral("org.freedesktop.Notifications"),
                             QStringLiteral("/org/freedesktop/Notifications"),
                             QStringLiteral("org.freedesktop.Notifications"), QDBusConnection::sessionBus());
        if (!iface.isValid())
            return false;
        QVariantMap hints;
        hints.insert(QStringLiteral("desktop-entry"), QStringLiteral("tenebrary"));
        hints.insert(QStringLiteral("urgency"), QVariant::fromValue<uchar>(1));
        const QStringList actions{QStringLiteral("default"), QStringLiteral("Open")};
        QDBusReply<uint> reply = iface.call(QStringLiteral("Notify"), QStringLiteral("Tenebrary"), uint(0),
                                            QStringLiteral("view-task"), title, body, actions, hints, int(-1));
        if (!reply.isValid())
            return false;
        m_keys.insert(reply.value(), key);
        return true;
    }

Q_SIGNALS:
    void activated(const QString &key);

private Q_SLOTS:
    void onActionInvoked(uint id, const QString &action)
    {
        Q_UNUSED(action)
        const auto it = m_keys.find(id);
        if (it != m_keys.end())
            Q_EMIT activated(it.value());
    }

private:
    QHash<uint, QString> m_keys;
};
