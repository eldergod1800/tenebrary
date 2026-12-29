// SPDX-License-Identifier: GPL-3.0-or-later
// Development helpers used by `pim --selftest`.
#pragma once

#include <QCoreApplication>
#include <QFile>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QWheelEvent>
#include <QIcon>
#include <QImage>
#include <QPixmap>
#include <QObject>
#include <QPointingDevice>
#include <QThread>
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
    /// Writes a text file (sample imports for the self-test).
    /// Whether the icon is drawn as itself, not as the stand-in for a missing one.
    Q_INVOKABLE bool hasIcon(const QString &name) const
    {
        const QImage icon = QIcon::fromTheme(name).pixmap(32, 32).toImage();
        return !icon.isNull() && icon != QIcon::fromTheme(QStringLiteral("no-such-icon-anywhere")).pixmap(32, 32).toImage();
    }
    Q_INVOKABLE bool writeText(const QString &path, const QString &text)
    {
        QFile f(path);
        if (!f.open(QIODevice::WriteOnly | QIODevice::Truncate))
            return false;
        return f.write(text.toUtf8()) >= 0;
    }

    /// Saves a screenshot of the whole window (drawer, toolbars, dialogs).
    Q_INVOKABLE bool grabWindow(QQuickWindow *window, const QString &path)
    {
        return window && window->grabWindow().save(path);
    }

    /// A real right-click at a window (scene) position.
    Q_INVOKABLE void rightClick(QQuickWindow *window, qreal x, qreal y)
    {
        if (!window)
            return;
        static quint64 stamp = 10000000;
        const QPointF p(x, y);
        for (const auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            const Qt::MouseButtons held = type == QEvent::MouseButtonPress ? Qt::RightButton : Qt::NoButton;
            QMouseEvent ev(type, p, window->mapToGlobal(p), Qt::RightButton, held, Qt::NoModifier,
                           QPointingDevice::primaryPointingDevice());
            stamp += 50;
            ev.setTimestamp(stamp);
            QCoreApplication::sendEvent(window, &ev);
            QCoreApplication::processEvents();
        }
    }

    /// A real left click at a window (scene) position.
    Q_INVOKABLE void click(QQuickWindow *window, qreal x, qreal y)
    {
        if (!window)
            return;
        static quint64 stamp = 20000000;
        const QPointF p(x, y);
        for (const auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
            const Qt::MouseButtons held = type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton;
            QMouseEvent ev(type, p, window->mapToGlobal(p), Qt::LeftButton, held, Qt::NoModifier,
                           QPointingDevice::primaryPointingDevice());
            stamp += 50;
            ev.setTimestamp(stamp);
            QCoreApplication::sendEvent(window, &ev);
            QCoreApplication::processEvents();
        }
        stamp += 2000; // the next one is not a double click
    }

    /// A real double-click at a window (scene) position.
    Q_INVOKABLE void doubleClick(QQuickWindow *window, qreal x, qreal y)
    {
        if (!window)
            return;
        static quint64 stamp = 40000000;
        const QPointF p(x, y);
        for (const auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease, QEvent::MouseButtonPress, QEvent::MouseButtonDblClick, QEvent::MouseButtonRelease}) {
            const Qt::MouseButtons held = type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton;
            QMouseEvent ev(type, p, window->mapToGlobal(p), Qt::LeftButton, held, Qt::NoModifier,
                           QPointingDevice::primaryPointingDevice());
            stamp += 50;
            ev.setTimestamp(stamp);
            QCoreApplication::sendEvent(window, &ev);
            QCoreApplication::processEvents();
        }
        stamp += 2000;
    }

    /// Turns the mouse wheel towards the user at a window (scene) position.
    Q_INVOKABLE void wheelDown(QQuickWindow *window, qreal x, qreal y, int notches)
    {
        if (!window)
            return;
        static quint64 stamp = 30000000;
        const QPointF p(x, y);
        for (int i = 0; i < notches; ++i) {
            QWheelEvent ev(p, window->mapToGlobal(p), QPoint(), QPoint(0, -120), Qt::NoButton, Qt::NoModifier,
                           Qt::NoScrollPhase, false);
            stamp += 50;
            ev.setTimestamp(stamp);
            QCoreApplication::sendEvent(window, &ev);
            QCoreApplication::processEvents();
        }
    }

    /// Types into whatever has the keyboard; "\n" is Enter.
    Q_INVOKABLE void type(QQuickWindow *window, const QString &text)
    {
        for (const QChar c : text) {
            const bool enter = c == QLatin1Char('\n');
            for (const auto t : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent ev(t, enter ? int(Qt::Key_Return) : int(c.toUpper().unicode()), Qt::NoModifier, enter ? QStringLiteral("\r") : QString(c));
                QCoreApplication::sendEvent(window, &ev);
            }
            QCoreApplication::processEvents();
        }
    }

    /// Presses the left button at (x1,y1), moves to (x2,y2) in steps and
    /// releases: a real drag through the window's event handling.
    /// Coordinates are window (scene) coordinates.
    Q_INVOKABLE void drag(QQuickWindow *window, qreal x1, qreal y1, qreal x2, qreal y2)
    {
        if (!window)
            return;
        // Real input has increasing timestamps; Qt Quick drops moves that
        // look like repeats of the same event.
        static quint64 stamp = 1000;
        auto send = [&](QEvent::Type type, QPointF p, Qt::MouseButton button, Qt::MouseButtons buttons) {
            QMouseEvent ev(type, p, window->mapToGlobal(p), button, buttons, Qt::NoModifier,
                           QPointingDevice::primaryPointingDevice());
            stamp += 16;
            ev.setTimestamp(stamp);
            QCoreApplication::sendEvent(window, &ev);
            QCoreApplication::processEvents();
        };
        const QPointF a(x1, y1), b(x2, y2);
        send(QEvent::MouseButtonPress, a, Qt::LeftButton, Qt::LeftButton);
        const int steps = 20;
        for (int i = 1; i <= steps; ++i) {
            send(QEvent::MouseMove, a + (b - a) * (qreal(i) / steps), Qt::NoButton, Qt::LeftButton);
            QThread::msleep(5);
        }
        send(QEvent::MouseButtonRelease, b, Qt::LeftButton, Qt::NoButton);
    }
};
