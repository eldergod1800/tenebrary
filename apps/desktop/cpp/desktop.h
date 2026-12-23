// SPDX-License-Identifier: GPL-3.0-or-later
// Living on the desktop: one running copy, the system tray icon and
// starting at login. Uses only Qt and freedesktop interfaces, so it works
// the same outside Plasma.
#pragma once

#include <QAction>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDBusVariant>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QIcon>
#include <QMenu>
#include <QObject>
#include <QSaveFile>
#include <QSettings>
#include <QStandardPaths>
#include <QString>
#include <QSystemTrayIcon>
#include <QTimer>
#include <QtQml/qqmlregistration.h>
#include <memory>

/// Receives what a second start of the app asks for.
class InstanceBus : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "com.tech4mortals.Tenebrary")

public:
    static InstanceBus *self()
    {
        static InstanceBus *bus = new InstanceBus(qApp);
        return bus;
    }

public Q_SLOTS:
    /// request: "show", "quick-memo" or "background" (nothing to do).
    Q_SCRIPTABLE void Request(const QString &request, const QString &token)
    {
        if (!token.isEmpty())
            qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8()); // Qt uses it when activating a window
        Q_EMIT requested(request);
    }

Q_SIGNALS:
    void requested(const QString &request);

private:
    using QObject::QObject;
};

/// Claims this vault's name on the session bus. If another copy has it, that
/// one gets the request and this returns true: exit. `instance` is the vault
/// folder when it isn't the usual one.
inline bool pim_hand_over(const QString &request, const QString &token, const QString &instance)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected())
        return false; // no session bus: nothing to coordinate with
    QString name = QStringLiteral("com.tech4mortals.Tenebrary");
    if (!instance.isEmpty())
        name += QStringLiteral(".v") + QString::fromLatin1(QCryptographicHash::hash(instance.toUtf8(), QCryptographicHash::Sha256).toHex().left(16));

    // The object first: once the name is ours, requests can arrive.
    bus.registerObject(QStringLiteral("/Tenebrary"), InstanceBus::self(), QDBusConnection::ExportScriptableSlots);
    if (bus.registerService(name))
        return false;

    auto call = QDBusMessage::createMethodCall(name, QStringLiteral("/Tenebrary"), QStringLiteral("com.tech4mortals.Tenebrary"), QStringLiteral("Request"));
    call << request << token;
    const QDBusMessage reply = bus.call(call, QDBus::Block, 5000);
    if (reply.type() == QDBusMessage::ErrorMessage)
        qWarning("Tenebrary is already running but doesn't answer: %s", qPrintable(reply.errorMessage()));
    return true; // never two copies on one vault
}

class Desktop : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    /// Off in the self-test: no tray icon, no saved settings.
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY changed)
    Q_PROPERTY(bool locked READ locked WRITE setLocked NOTIFY changed)
    Q_PROPERTY(bool trayShown READ trayShown NOTIFY changed)
    Q_PROPERTY(bool keepRunning READ keepRunning WRITE setKeepRunning NOTIFY changed)
    Q_PROPERTY(bool autostart READ autostart WRITE setAutostart NOTIFY changed)

public:
    explicit Desktop(QObject *parent = nullptr)
        : QObject(parent)
    {
        // Windows come and go; only Quit (or closing without a tray) ends it.
        QGuiApplication::setQuitOnLastWindowClosed(false);
        connect(InstanceBus::self(), &InstanceBus::requested, this, [this](const QString &request) {
            if (request == QLatin1String("quick-memo"))
                Q_EMIT quickMemoRequested();
            else if (request == QLatin1String("show"))
                Q_EMIT showRequested();
        });
        // At login the tray may appear after us. Qt remembers its first
        // answer to "is there a tray?", so don't ask Qt until there is one.
        m_trayWait.setInterval(2000);
        connect(&m_trayWait, &QTimer::timeout, this, &Desktop::tryTray);
        QTimer::singleShot(0, this, [this] {
            if (m_active && QCoreApplication::arguments().contains(QLatin1String("--quick-memo")))
                Q_EMIT quickMemoRequested(); // first start, not handed over
        });
    }

    bool active() const { return m_active; }
    void setActive(bool on)
    {
        if (on == m_active)
            return;
        m_active = on;
        if (on) {
            m_trayWait.start();
            QTimer::singleShot(0, this, &Desktop::tryTray);
        } else {
            m_trayWait.stop();
            m_tray.reset();
        }
        Q_EMIT changed();
    }

    bool locked() const { return m_locked; }
    void setLocked(bool locked)
    {
        if (locked == m_locked)
            return;
        m_locked = locked;
        updateTray();
        Q_EMIT changed();
    }

    /// Really in a tray right now: only then may closing hide the window.
    bool trayShown() const { return m_tray && m_tray->isVisible() && trayHost(); }

    bool keepRunning() const { return QSettings().value(QStringLiteral("keepRunning"), true).toBool(); }
    void setKeepRunning(bool on)
    {
        QSettings().setValue(QStringLiteral("keepRunning"), on);
        Q_EMIT changed();
    }

    /// True the first time the window is hidden, to explain it once.
    Q_INVOKABLE bool firstHide()
    {
        QSettings s;
        if (s.value(QStringLiteral("trayExplained")).toBool())
            return false;
        s.setValue(QStringLiteral("trayExplained"), true);
        return true;
    }

    bool autostart() const { return QFile::exists(autostartFile()); }
    void setAutostart(bool on)
    {
        const QString path = autostartFile();
        if (on) {
            QDir().mkpath(QFileInfo(path).absolutePath());
            QSaveFile f(path);
            if (f.open(QIODevice::WriteOnly)) {
                f.write(autostartText(command()).toUtf8());
                f.commit();
            }
        } else {
            QFile::remove(path);
        }
        Q_EMIT changed();
    }

    static QString autostartFile()
    {
        return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/autostart/tenebrary.desktop");
    }

Q_SIGNALS:
    void changed();
    void showRequested();
    void quickMemoRequested();
    void lockRequested();
    void quitRequested();

private:
    // The installed command. A path into /nix/store would be gone after an
    // update, so then the plain name.
    static QString command()
    {
        const QString found = QStandardPaths::findExecutable(QStringLiteral("tenebrary"));
        if (found.startsWith(QLatin1String("/nix/store/")))
            return QStringLiteral("tenebrary");
        return found.isEmpty() ? QCoreApplication::applicationFilePath() : found;
    }

    static QString autostartText(QString exec)
    {
        // Desktop entry quoting (twice escaped: string value, then Exec).
        exec.replace(QLatin1String("\\"), QLatin1String("\\\\\\\\")).replace(QLatin1String("\""), QLatin1String("\\\\\""));
        exec.replace(QLatin1String("$"), QLatin1String("\\\\$")).replace(QLatin1String("`"), QLatin1String("\\\\`")).replace(QLatin1String("%"), QLatin1String("%%"));
        return QStringLiteral("[Desktop Entry]\nType=Application\nName=Tenebrary\nComment=Reminders in the background\nExec=\"%1\" --background\n"
                              "Icon=tenebrary\nTerminal=false\n")
            .replace(QLatin1String("%1"), exec);
    }

    static bool trayHost()
    {
        auto call = QDBusMessage::createMethodCall(QStringLiteral("org.kde.StatusNotifierWatcher"), QStringLiteral("/StatusNotifierWatcher"),
                                                   QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
        call << QStringLiteral("org.kde.StatusNotifierWatcher") << QStringLiteral("IsStatusNotifierHostRegistered");
        const QDBusReply<QDBusVariant> r = QDBusConnection::sessionBus().call(call, QDBus::Block, 1000);
        return r.isValid() && r.value().variant().toBool();
    }

    void tryTray()
    {
        if (!m_active || m_tray || !trayHost())
            return;
        m_trayWait.stop();
        m_menu = std::make_unique<QMenu>();
        connect(m_menu->addAction(tr("Open Tenebrary")), &QAction::triggered, this, &Desktop::showRequested);
        connect(m_menu->addAction(QIcon::fromTheme(QStringLiteral("document-new")), tr("Quick memo")), &QAction::triggered, this, &Desktop::quickMemoRequested);
        m_menu->addSeparator();
        m_lock = m_menu->addAction(QIcon::fromTheme(QStringLiteral("object-locked")), tr("Lock"));
        connect(m_lock, &QAction::triggered, this, &Desktop::lockRequested);
        connect(m_menu->addAction(QIcon::fromTheme(QStringLiteral("application-exit")), tr("Quit")), &QAction::triggered, this, &Desktop::quitRequested);

        m_tray = std::make_unique<QSystemTrayIcon>(QIcon(QStringLiteral(":/qt/qml/org/pim/desktop/icons/tenebrary.svg")));
        m_tray->setContextMenu(m_menu.get());
        connect(m_tray.get(), &QSystemTrayIcon::activated, this, [this](QSystemTrayIcon::ActivationReason why) {
            if (why == QSystemTrayIcon::Trigger || why == QSystemTrayIcon::DoubleClick)
                Q_EMIT showRequested();
            else if (why == QSystemTrayIcon::MiddleClick)
                Q_EMIT quickMemoRequested();
        });
        updateTray();
        m_tray->show();
        Q_EMIT changed();
    }

    void updateTray()
    {
        if (!m_tray)
            return;
        m_tray->setToolTip(m_locked ? tr("Tenebrary (locked: no reminders)") : tr("Tenebrary"));
        m_lock->setEnabled(!m_locked);
    }

    bool m_active = false;
    bool m_locked = true;
    QTimer m_trayWait;
    std::unique_ptr<QMenu> m_menu; // outlives the tray icon that shows it
    std::unique_ptr<QSystemTrayIcon> m_tray;
    QAction *m_lock = nullptr;
};
