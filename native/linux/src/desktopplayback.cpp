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
// Shorter ones are clips that loop, and don't take over from the music.
constexpr double shortest = 5;

// The video, whatever it is: the desktop may show this while it is locked, so
// it has no name.
QDBusObjectPath track()
{
    return QDBusObjectPath(QStringLiteral("/io/github/pixvitta/video"));
}

qlonglong microseconds(double seconds)
{
    return qlonglong(seconds * 1e6);
}

QString service()
{
    return QStringLiteral("org.mpris.MediaPlayer2.pixvitta.instance%1").arg(QCoreApplication::applicationPid());
}

// What can keep the screen on. Which of them there is depends on the desktop,
// and some have both.
struct Inhibitor
{
    QString service, path, interface;
};

const Inhibitor inhibitors[] = {
    {QStringLiteral("org.freedesktop.ScreenSaver"), QStringLiteral("/org/freedesktop/ScreenSaver"),
     QStringLiteral("org.freedesktop.ScreenSaver")},
    {QStringLiteral("org.freedesktop.PowerManagement"), QStringLiteral("/org/freedesktop/PowerManagement/Inhibit"),
     QStringLiteral("org.freedesktop.PowerManagement.Inhibit")},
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
        connect(player, &VideoItem::sourceChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::pausedChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::failedChanged, this, &DesktopPlayback::update);
        connect(player, &VideoItem::playbackChanged, this, &DesktopPlayback::update);
    }
    update();
    emit playerChanged();
}

void DesktopPlayback::update()
{
    if (!m_bus.isConnected())
        return;
    const bool there = m_player && !m_player->source().isEmpty() && !m_player->failed();
    const double duration = there ? m_player->duration() : 0;
    const bool playing = there && !m_player->paused() && duration > 0;
    setKeepingAwake(playing);

    const double before = std::exchange(m_position, there ? m_player->position() : 0);
    auto *player = findChild<MprisPlayer *>();
    const QString status = player->status();
    const bool statusChanged = std::exchange(m_status, status) != status;
    const bool durationChanged = std::exchange(m_duration, duration) != duration;
    if (!m_offered) {
        setOffered(playing && duration >= shortest);
        return;
    }
    // While the next video of a collection starts it has no duration yet.
    if (!there || (duration > 0 && duration < shortest)) {
        setOffered(false);
        return;
    }
    if (statusChanged)
        tellChanged({{QStringLiteral("PlaybackStatus"), status}});
    if (durationChanged && duration > 0)
        tellChanged({{QStringLiteral("Metadata"), player->metadata()}});
    // The desktop counts along by itself, unless told that playback jumped.
    if (std::abs(m_position - before) > 1)
        emit player->Seeked(microseconds(m_position));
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
        bus.send(call(inhibitor, QStringLiteral("UnInhibit"), {cookie}));
    };
    for (const Inhibitor &inhibitor : inhibitors) {
        if (!awake) {
            if (m_cookies.contains(inhibitor.service))
                release(inhibitor, m_cookies.take(inhibitor.service));
            continue;
        }
        const QVariantList arguments{QGuiApplication::applicationDisplayName(), tr("Playing a video")};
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

double MprisPlayer::volume() const
{
    return player() && !player()->muted() ? player()->volume() : 0;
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
    if (player() && track == ::track() && position >= 0 && position <= player()->duration())
        player()->seek(position);
}
