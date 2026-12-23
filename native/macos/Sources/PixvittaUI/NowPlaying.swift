import CPixvitta
import MediaPlayer

/// Offers the video to the system from when it is first heard until it is
/// gone: the media keys and the system's own player controls work on it. It
/// never says the file's name, only the app's.
///
/// Like browsers, it leaves the controls to what already has them, such as
/// music, for a video without sound or too short to be worth controlling.
@MainActor
final class NowPlaying {
    private weak var player: Player?
    private var shown: Shown?
    private static let shortest = 5.0

    private struct Shown {
        var duration: Double
        var paused: Bool
        /// The position, and when it was that.
        var position: Double
        var at = ProcessInfo.processInfo.systemUptime

        /// Where the system thinks playback is.
        var expected: Double { paused ? position : position + ProcessInfo.processInfo.systemUptime - at }
    }

    init(player: Player) {
        self.player = player
        let commands = MPRemoteCommandCenter.shared()
        handle(commands.playCommand) { player, _ in player.setPaused(false) }
        handle(commands.pauseCommand) { player, _ in player.setPaused(true) }
        handle(commands.togglePlayPauseCommand) { player, _ in player.setPaused(!player.paused) }
        handle(commands.stopCommand) { player, _ in
            player.setPaused(true)
            player.seek(to: 0)
        }
        handle(commands.changePlaybackPositionCommand) { player, position in
            if let position { player.seek(to: position) }
        }
    }

    /// The system may ask on any thread.
    private func handle(_ command: MPRemoteCommand, _ run: @escaping @MainActor (Player, _ position: Double?) -> Void) {
        command.isEnabled = false
        command.addTarget { @Sendable [weak player] event in
            let position = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime
            DispatchQueue.main.async { MainActor.assumeIsolated { if let player { run(player, position) } } }
            return .success
        }
    }

    /// Call it with where playback is now, or nil when there is no video.
    /// `paused` also goes for one that hasn't started, and `audible` is
    /// whether its sound, if it has any, can be heard.
    func follow(_ playback: pv_playback?, paused: Bool, audible: Bool) {
        guard let playback, !playback.failed else { return show(nil) }
        var now = Shown(duration: playback.duration, paused: paused, position: playback.position)
        if let shown, now.duration == 0 {
            // While the next video of a collection starts, only whether it
            // will play is known.
            now.duration = shown.duration
            now.position = shown.expected
        } else if now.duration < Self.shortest || !playback.has_sound || shown == nil && (paused || !audible) {
            return show(nil)
        }
        // The system counts along by itself, unless told that playback jumped.
        // The duration of a file that doesn't say it grows as it is read.
        if let shown, abs(shown.duration - now.duration) < 1, shown.paused == now.paused,
           abs(shown.expected - now.position) < 1 { return }
        show(now)
    }

    private func show(_ now: Shown?) {
        guard now != nil || shown != nil else { return }
        if (now == nil) != (shown == nil) {
            let commands = MPRemoteCommandCenter.shared()
            for command in [commands.playCommand, commands.pauseCommand, commands.togglePlayPauseCommand,
                            commands.stopCommand, commands.changePlaybackPositionCommand] {
                command.isEnabled = now != nil
            }
        }
        shown = now
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = now.map {
            [
                MPMediaItemPropertyTitle: "Pixvitta",
                MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.video.rawValue,
                MPMediaItemPropertyPlaybackDuration: $0.duration,
                MPNowPlayingInfoPropertyElapsedPlaybackTime: $0.position,
                MPNowPlayingInfoPropertyPlaybackRate: $0.paused ? 0.0 : 1.0,
            ]
        }
        center.playbackState = now.map { $0.paused ? .paused : .playing } ?? .stopped
    }
}
