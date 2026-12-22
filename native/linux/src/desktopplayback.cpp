#include "desktopplayback.h"

#include <QCoreApplication>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QGuiApplication>

#include <cmath>
#include <utility>

namespace {

const QString path = QStringLiteral("/org/mpris/MediaPlayer2");
// Shorter ones are clips that loop. Like those without sound, they don't take
// the media keys from the music.
constexpr double shortest = 5;

qlonglong microseconds(double seconds)
{
    return qlonglong(seconds * 1e6);
}

QString service()
{
    return QStringLiteral("org.mpris.MediaPlayer2.pixvitta.instance%1").arg(QCoreApplication::applicationPid());
}

// What can keep the screen on. Which of them there is depends on the desktop,
// and some have several.
struct Inhibitor
{
    QString service, path, interface;
    // The method that lets it turn off again.
    QString release = QStringLiteral("UnInhibit");
};

const QString sessionManager = QStringLiteral("org.gnome.SessionManager");

const Inhibitor inhibitors[] = {
    {QStringLiteral("org.freedesktop.ScreenSaver"), QStringLiteral("/org/freedesktop/ScreenSaver"),
     QStringLiteral("org.freedesktop.ScreenSaver")},
    {QStringLiteral("org.freedesktop.PowerManagement"), QStringLiteral("/org/freedesktop/PowerManagement/Inhibit"),
     QStringLiteral("org.freedesktop.PowerManagement.Inhibit")},
    // GNOME's, which MATE and Cinnamon have too.
    {sessionManager, QStringLiteral("/org/gnome/SessionManager"), sessionManager, QStringLiteral("Uninhibit")},
};

QDBusMessage call(const Inhibitor &inhibitor, const QString &method, const QVariantList &arguments)
{
    QDBusMessage message = QDBusMessage::createMethodCall(inhibitor.service, inhibitor.path, inhibitor.interface, method);
    message.setArguments(arguments);
    // One that isn't running has no say over the screen.
    message.setAutoStartService(false);
    return message;
}

} // namespace

DesktopPlayback::DesktopPlayback(QObject *parent)
    : QObject(parent)
    , m_bus(QDBusConnection::sessionBus())
{
    new MprisApp(this);
    new MprisPlayer(this);
}

DesktopPlayback::~DesktopPlayback()
{
    setKeepingAwake(false);
    setOffered(false);
}

void DesktopPlayback::setPlayer(VideoItem *player)
{
    if (player == m_player)
        return;
    if (m_player)
        m_player->disconnect(this);
    m_player = player;
    if (player) {
        connect(player, &VideoItem::sourceChanged, this, [this] {
            ++m_videos;
            update();
        });
        connect(player, &VideoItem::pausedChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::failedChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::playbackChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::mutedChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::volumeChanged, this, &DesktopPlayback::update);
    }
    update();
    emit playerChanged();
}

void DesktopPlayback::setMinimized(bool minimized)
{
    if (minimized == m_minimized)
        return;
    m_minimized = minimized;
    update();
    emit minimizedChanged();
}

void DesktopPlayback::update()
{
    if (!m_bus.isConnected())
        return;
    const bool there = m_player && !m_player->source().isEmpty() && !m_player->failed();
    const double duration = there ? m_player->duration() : 0;
    const bool playing = there && !m_player->paused() && duration > 0;
    setKeepingAwake(playing && !m_minimized);

    const double position = there ? m_player->position() : 0;
    // The desktop counts along by itself while the status is "Playing".
    const double expected = m_told + (m_status == QLatin1String("Playing") ? m_sinceTold.elapsed() / 1000.0 : 0);
    auto *player = findChild<MprisPlayer *>();
    const QString status = player->status();
    const bool statusChanged = std::exchange(m_status, status) != status;
    if (!m_offered) {
        m_told = position;
        m_sinceTold.start();
        setOffered(playing && duration >= shortest && m_player->hasSound() && !m_player->muted()
                   && m_player->volume() > 0);
        return;
    }
    // While the next video of a collection starts it has no duration yet.
    if (!there || (duration > 0 && (duration < shortest || !m_player->hasSound()))) {
        setOffered(false);
        return;
    }
    if (statusChanged)
        tellChanged({{QStringLiteral("PlaybackStatus"), status}});
    const QVariantMap metadata = player->metadata();
    if (duration > 0 && metadata != m_metadata) {
        m_metadata = metadata;
        tellChanged({{QStringLiteral("Metadata"), metadata}});
    }
    const bool jumped = std::abs(position - expected) > 1;
    if (statusChanged || jumped) {
        m_told = jumped ? position : expected;
        m_sinceTold.start();
    }
    if (jumped)
        emit player->Seeked(microseconds(position));
}

void DesktopPlayback::setOffered(bool offered)
{
    if (offered == m_offered)
        return;
    if (offered) {
        // The object first, as desktops look at it as soon as the service is there.
        if (!m_bus.registerObject(path, this, QDBusConnection::ExportAdaptors))
            return;
        if (!m_bus.registerService(service())) {
            m_bus.unregisterObject(path);
            return;
        }
    } else {
        m_bus.unregisterService(service());
        m_bus.unregisterObject(path);
    }
    m_offered = offered;
}

void DesktopPlayback::tellChanged(const QVariantMap &properties)
{
    QDBusMessage message = QDBusMessage::createSignal(path, QStringLiteral("org.freedesktop.DBus.Properties"),
                                                      QStringLiteral("PropertiesChanged"));
    message.setArguments({QStringLiteral("org.mpris.MediaPlayer2.Player"), properties, QStringList()});
    m_bus.send(message);
}

void DesktopPlayback::setKeepingAwake(bool awake)
{
    if (awake == m_awake)
        return;
    m_awake = awake;
    const int change = ++m_awakeChanges;
    const auto release = [bus = m_bus](const Inhibitor &inhibitor, uint cookie) {
        bus.send(call(inhibitor, inhibitor.release, {cookie}));
    };
    for (const Inhibitor &inhibitor : inhibitors) {
        if (!awake) {
            if (m_cookies.contains(inhibitor.service))
                release(inhibitor, m_cookies.take(inhibitor.service));
            continue;
        }
        const QString app = QGuiApplication::applicationDisplayName(), reason = tr("Playing a video");
        // The session manager also takes a window, of which 0 is none, and
        // what to hold off, of which 8 is the session going idle.
        const QVariantList arguments = inhibitor.service == sessionManager ? QVariantList{app, 0u, reason, 8u}
                                                                           : QVariantList{app, reason};
        auto *watcher = new QDBusPendingCallWatcher(
            m_bus.asyncCall(call(inhibitor, QStringLiteral("Inhibit"), arguments)), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, inhibitor, change, release] {
            const QDBusPendingReply<uint> reply = *watcher;
            watcher->deleteLater();
            if (reply.isError())
                return;
            if (change == m_awakeChanges)
                m_cookies.insert(inhibitor.service, reply.value());
            else
                release(inhibitor, reply.value());
        });
    }
}

QString MprisApp::identity() const
{
    return QGuiApplication::applicationDisplayName();
}

QDBusObjectPath MprisPlayer::track() const
{
    const int videos = static_cast<DesktopPlayback *>(parent())->videos();
    return QDBusObjectPath(QStringLiteral("/io/github/pixvitta/video/%1").arg(videos));
}

VideoItem *MprisPlayer::player() const
{
    return static_cast<DesktopPlayback *>(parent())->player();
}

QString MprisPlayer::status() const
{
    return player() && !player()->paused() ? QStringLiteral("Playing") : QStringLiteral("Paused");
}

QVariantMap MprisPlayer::metadata() const
{
    return {{QStringLiteral("mpris:trackid"), QVariant::fromValue(track())},
            {QStringLiteral("mpris:length"), microseconds(player() ? player()->duration() : 0)},
            {QStringLiteral("xesam:title"), QGuiApplication::applicationDisplayName()}};
}

qlonglong MprisPlayer::position() const
{
    return microseconds(player() ? player()->position() : 0);
}

void MprisPlayer::Pause()
{
    if (player())
        player()->setPaused(true);
}

void MprisPlayer::Play()
{
    if (player())
        player()->setPaused(false);
}

void MprisPlayer::PlayPause()
{
    if (player())
        player()->setPaused(!player()->paused());
}

void MprisPlayer::Stop()
{
    Pause();
    if (player())
        player()->seek(0);
}

void MprisPlayer::Seek(qlonglong microseconds)
{
    if (player())
        player()->seekBy(double(microseconds) / 1e6);
}

void MprisPlayer::SetPosition(const QDBusObjectPath &track, qlonglong microseconds)
{
    // One for a video that is gone is to be ignored, and one out of range.
    const double position = double(microseconds) / 1e6;
    if (player() && track == this->track() && position >= 0 && position <= player()->duration())
        player()->seek(position);
}
