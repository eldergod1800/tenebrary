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
#include <QDateTime>
#include <QDir>
#include <QEvent>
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

/// The app's id when it runs as a Flatpak, else empty.
inline QString pim_flatpak_id()
{
    return QFile::exists(QStringLiteral("/.flatpak-info")) ? qEnvironmentVariable("FLATPAK_ID") : QString();
}

/// Which .desktop file is ours: gives windows and notifications their name and
/// icon (a Nix-wrapped program would otherwise be ".tenebrary-wrapped").
inline void pim_desktop_file()
{
    const QString id = pim_flatpak_id();
    QGuiApplication::setDesktopFileName(id.isEmpty() ? QStringLiteral("tenebrary") : id);
}

/// The desktop's portal (file windows, light or dark, shortcuts) finds out who
/// a program is the first time it asks for something, and remembers it for the
/// connection. Any question will do; the answer isn't needed.
inline void pim_meet_portal()
{
    QDBusMessage ask = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.portal.Desktop"),
                                                      QStringLiteral("/org/freedesktop/portal/desktop"),
                                                      QStringLiteral("org.freedesktop.portal.Settings"),
                                                      QStringLiteral("Read"));
    ask << QStringLiteral("org.freedesktop.appearance") << QStringLiteral("color-scheme");
    QDBusConnection::sessionBus().call(ask, QDBus::Block, 3000);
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
    /// Lock after this many minutes without using the app; 0 = never.
    Q_PROPERTY(int autoLockMinutes READ autoLockMinutes WRITE setAutoLockMinutes NOTIFY changed)
    /// The memo board: all cards the same height, or each as tall as its text.
    Q_PROPERTY(bool sameSizeMemos READ sameSizeMemos WRITE setSameSizeMemos NOTIFY changed)
    Q_PROPERTY(bool autostart READ autostart WRITE setAutostart NOTIFY changed)
    Q_PROPERTY(bool flatpak READ flatpak CONSTANT)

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
        // Compared by the clock, so time asleep counts too.
        m_idleCheck.setInterval(5000);
        connect(&m_idleCheck, &QTimer::timeout, this, &Desktop::checkIdle);
        m_autoLock = QSettings().value(QStringLiteral("autoLockMinutes"), 0).toInt();
        qApp->installEventFilter(this);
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
        used();
        watchIdle();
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

    bool sameSizeMemos() const { return QSettings().value(QStringLiteral("sameSizeMemos"), true).toBool(); }
    void setSameSizeMemos(bool on)
    {
        QSettings().setValue(QStringLiteral("sameSizeMemos"), on);
        Q_EMIT changed();
    }

    int autoLockMinutes() const { return m_autoLock; }
    void setAutoLockMinutes(int minutes)
    {
        m_autoLock = qMax(0, minutes);
        QSettings().setValue(QStringLiteral("autoLockMinutes"), m_autoLock);
        used();
        watchIdle();
        Q_EMIT changed();
    }
    /// Self-test: as if the app was last used `ms` ago.
    Q_INVOKABLE void pretendIdle(double ms) { m_lastUsed -= qint64(ms); }

    bool eventFilter(QObject *, QEvent *e) override
    {
        switch (e->type()) {
        case QEvent::KeyPress:
        case QEvent::InputMethod:
        case QEvent::MouseButtonPress:
        case QEvent::MouseMove:
        case QEvent::Wheel:
        case QEvent::TouchBegin:
        case QEvent::TouchUpdate:
        case QEvent::TabletMove:
        case QEvent::TabletPress:
            // Back after the time was up (the computer slept): lock, but not
            // while this event is on its way to a page.
            if (idleTooLong())
                QTimer::singleShot(0, this, &Desktop::checkIdle);
            else
                used();
            break;
        default:
            break;
        }
        return false;
    }

    /// The main window as it was last: {width, height, maximized}. (Wayland
    /// doesn't let an app choose its position.) Empty the first time.
    Q_INVOKABLE QVariantMap windowState() const
    {
        QSettings s;
        if (!s.contains(QStringLiteral("window/width")))
            return {};
        return {{QStringLiteral("width"), s.value(QStringLiteral("window/width")).toInt()},
                {QStringLiteral("height"), s.value(QStringLiteral("window/height")).toInt()},
                {QStringLiteral("maximized"), s.value(QStringLiteral("window/maximized")).toBool()}};
    }
    Q_INVOKABLE void saveWindowState(int width, int height, bool maximized)
    {
        QSettings s;
        s.setValue(QStringLiteral("window/width"), width);
        s.setValue(QStringLiteral("window/height"), height);
        s.setValue(QStringLiteral("window/maximized"), maximized);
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

    bool flatpak() const { return !pim_flatpak_id().isEmpty(); }

    bool autostart() const
    {
        // A Flatpak can't look at the system's list, only remember the answer.
        if (!pim_flatpak_id().isEmpty())
            return QSettings().value(QStringLiteral("autostart")).toBool();
        return QFile::exists(autostartFile());
    }
    void setAutostart(bool on)
    {
        if (!pim_flatpak_id().isEmpty())
            return askAutostart(on);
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

public Q_SLOTS:
    /// The desktop's answer to askAutostart (0: allowed).
    void autostartAnswered(uint response, const QVariantMap &results)
    {
        if (response == 0)
            QSettings().setValue(QStringLiteral("autostart"), results.value(QStringLiteral("autostart")).toBool());
        Q_EMIT changed();
    }

Q_SIGNALS:
    void changed();
    void showRequested();
    void quickMemoRequested();
    void lockRequested();
    void autoLockRequested();
    void quitRequested();

private:
    // From inside a Flatpak the desktop has to do it, and may ask the user.
    void askAutostart(bool on)
    {
        QDBusConnection bus = QDBusConnection::sessionBus();
        // The answer comes as a signal from an object named after us and the token.
        const QString token = QStringLiteral("tenebrary%1").arg(QDateTime::currentMSecsSinceEpoch());
        const QString me = bus.baseService().mid(1).replace(QLatin1Char('.'), QLatin1Char('_'));
        bus.connect(QStringLiteral("org.freedesktop.portal.Desktop"), QStringLiteral("/org/freedesktop/portal/desktop/request/%1/%2").arg(me, token),
                    QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"), this, SLOT(autostartAnswered(uint, QVariantMap)));
        auto call = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.portal.Desktop"), QStringLiteral("/org/freedesktop/portal/desktop"),
                                                   QStringLiteral("org.freedesktop.portal.Background"), QStringLiteral("RequestBackground"));
        call << QString()
             << QVariantMap{{QStringLiteral("handle_token"), token},
                            {QStringLiteral("reason"), tr("Show reminders after you log in")},
                            {QStringLiteral("autostart"), on},
                            {QStringLiteral("commandline"), QStringList{QStringLiteral("tenebrary"), QStringLiteral("--background")}}};
        bus.asyncCall(call);
        Q_EMIT changed(); // until it's answered, as it was
    }

    // The installed command; for an AppImage the file it was started from
    // (what's inside is only there while it runs). A path into /nix/store would be gone after an
    // update, so then the plain name.
    static QString command()
    {
        const QString image = qEnvironmentVariable("APPIMAGE");
        if (!image.isEmpty() && !qEnvironmentVariable("APPDIR").isEmpty() && QCoreApplication::applicationFilePath().startsWith(qEnvironmentVariable("APPDIR")))
            return image;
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

    void used() { m_lastUsed = QDateTime::currentMSecsSinceEpoch(); }
    void watchIdle()
    {
        if (m_autoLock > 0 && !m_locked)
            m_idleCheck.start();
        else
            m_idleCheck.stop();
    }
    bool idleTooLong()
    {
        if (m_autoLock <= 0 || m_locked)
            return false;
        const qint64 now = QDateTime::currentMSecsSinceEpoch();
        if (now < m_lastUsed)
            m_lastUsed = now; // the clock was set back
        return now - m_lastUsed >= qint64(m_autoLock) * 60000;
    }
    void checkIdle()
    {
        if (idleTooLong())
            Q_EMIT autoLockRequested();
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
        m_tray->setToolTip(m_locked ? tr("Tenebrary (locked)") : tr("Tenebrary"));
        m_lock->setEnabled(!m_locked);
    }

    bool m_active = false;
    bool m_locked = true;
    int m_autoLock = 0;
    qint64 m_lastUsed = 0;
    QTimer m_idleCheck;
    QTimer m_trayWait;
    std::unique_ptr<QMenu> m_menu; // outlives the tray icon that shows it
    std::unique_ptr<QSystemTrayIcon> m_tray;
    QAction *m_lock = nullptr;
};
