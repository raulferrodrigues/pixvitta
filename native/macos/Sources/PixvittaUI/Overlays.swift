import SwiftUI

extension Glass {
    /// Dark enough for white text over a bright picture.
    static let overMedia = Glass.regular.tint(.black.opacity(0.4))
}

/// What a video's controls and the stage tell each other.
@MainActor @Observable
final class VideoControlsState {
    /// The pointer moved a moment ago.
    var awake = true
    /// The seek slider is held. The video is paused meanwhile, but still
    /// shows as playing if it was.
    private(set) var scrubbing = false
    private(set) var resumes = false

    func startScrub(playing: Bool) {
        scrubbing = true
        resumes = playing
    }

    func endScrub() {
        scrubbing = false
        resumes = false
    }

    /// A drag belongs to the video it started on.
    func sourceChanged() { endScrub() }
}

/// Playback controls that float over a video: play or pause, the time, a seek
/// bar, the volume and looping. The volume and mute are settings, so the
/// player follows those.
struct VideoControls: View {
    let viewer: Viewer
    let player: Player
    let state: VideoControlsState

    private var showsPaused: Bool { player.paused && !state.resumes }

    var body: some View {
        HStack(spacing: 10) {
            button(showsPaused ? "play.fill" : "pause.fill", showsPaused ? "Play" : "Pause") {
                player.setPaused(!player.paused)
            }
            .font(.system(size: 17))
            Text(time(player.position))
            Slider(value: Binding { min(player.position, player.duration) } set: { player.seek(to: $0) },
                   in: 0...max(player.duration, 0.01)) { editing in
                if editing {
                    state.startScrub(playing: !player.paused)
                    player.setPaused(true)
                } else {
                    let resumes = state.resumes
                    state.endScrub()
                    if resumes { player.setPaused(false) }
                }
            }
            .accessibilityLabel("Position")
            .disabled(player.duration == 0)
            Text(time(player.duration)).opacity(0.8)
            button(volumeSymbol, muted ? "Unmute" : "Mute") { viewer.change(\.video_muted, to: !muted) }
                .frame(width: 22)
            Slider(value: Binding { muted ? 0 : viewer.settings.video_volume } set: { volume in
                viewer.change(\.video_volume, to: volume)
                viewer.change(\.video_muted, to: volume == 0)
            }, in: 0...1)
            .frame(width: 72)
            .accessibilityLabel("Volume")
            button("repeat", viewer.looping ? "Don’t Loop" : "Loop") { viewer.looping.toggle() }
                .opacity(viewer.looping ? 1 : 0.45)
        }
        .controlSize(.small)
        .font(.system(size: 12, weight: .medium).monospacedDigit())
        // Not the system's label colours, which fade into a bright video.
        .foregroundStyle(.white)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .glassEffect(.overMedia, in: .capsule)
    }

    private var muted: Bool { viewer.settings.video_muted }

    private var volumeSymbol: String {
        let volume = viewer.settings.video_volume
        return muted || volume == 0 ? "speaker.slash.fill" : volume < 0.5 ? "speaker.wave.1.fill" : "speaker.wave.2.fill"
    }

    private func button(_ symbol: String, _ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).frame(width: 24, height: 28).contentShape(.rect)
        }
        .buttonStyle(.plain)
        .focusable(false)
        .help(title)
        .accessibilityLabel(title)
    }

    private func time(_ seconds: Double) -> String {
        let total = Int(max(0, seconds))
        let (hours, minutes, rest) = (total / 3600, total % 3600 / 60, total % 60)
        let end = rest < 10 ? "0\(rest)" : "\(rest)"
        return hours > 0 ? "\(hours):\(minutes < 10 ? "0" : "")\(minutes):\(end)" : "\(minutes):\(end)"
    }
}

/// Moves to another file, at a side of the immersive layout.
struct StepButton: View {
    let viewer: Viewer
    let by: Int

    var body: some View {
        Button {
            viewer.step(by)
        } label: {
            Image(systemName: by > 0 ? "chevron.right" : "chevron.left")
                .font(.system(size: 18, weight: .semibold))
                .frame(width: 44, height: 44)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .focusable(false)
        .glassEffect(.overMedia.interactive(), in: .circle)
        .disabled(!viewer.canStep(by))
        .help(by > 0 ? "Next" : "Previous")
        .accessibilityLabel(by > 0 ? "Next" : "Previous")
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

@MainActor @Observable
final class FlashState {
    var name = ""
}

/// The name of the file that has just come on screen.
struct FilenameFlash: View {
    let state: FlashState

    var body: some View {
        Text(state.name)
            .font(.system(size: 13, weight: .medium))
            .lineLimit(1)
            .truncationMode(.middle)
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .glassEffect(.overMedia, in: .capsule)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
    }
}

/// Why the last thing asked for didn't work, or something else to say.
struct ErrorNotice: View {
    let viewer: Viewer
    /// Stays while the notice fades away.
    private let last = State(initialValue: "")

    var body: some View {
        HStack(spacing: 10) {
            if viewer.notice == nil { Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow) }
            Text(viewer.error ?? viewer.notice ?? last.wrappedValue).lineLimit(2)
            if viewer.signInNeeded { SignInButton().buttonStyle(.glass).controlSize(.small) }
            Button {
                viewer.dismissError()
            } label: {
                Image(systemName: "xmark").font(.system(size: 11, weight: .bold)).frame(width: 22, height: 22)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .accessibilityLabel("Dismiss")
        }
        .font(.system(size: 13))
        .padding(.leading, 16)
        .padding(.trailing, 10)
        .padding(.vertical, 9)
        .glassEffect(.overMedia, in: .capsule)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .onChange(of: viewer.error ?? viewer.notice, initial: true) { _, text in
            if let text { last.wrappedValue = text }
        }
    }
}

/// What stands in for the media when there is none, or it can't be shown.
struct StageMessage: View {
    let viewer: Viewer

    private var problem: String {
        guard let file = viewer.current else { return "" }
        return file.isFromWeb ? "“\(file.name)” could not be loaded. Refresh the source to try again."
            : "“\(file.name)” may be damaged, or in a format Pixvitta doesn’t know."
    }

    var body: some View {
        if viewer.count > 0 {
            ContentUnavailableView("Can’t Show This File", systemImage: "exclamationmark.triangle",
                                   description: Text(problem))
        } else {
            ContentUnavailableView {
                Label("No Images or Videos", systemImage: "photo.on.rectangle.angled")
            } description: {
                Text("There is nothing to show in “\(viewer.collection?.title ?? "")”.")
            } actions: {
                HStack {
                    Button("Open Folder…") { NSApp.sendAction(#selector(Commands.openFolder), to: nil, from: nil) }
                    Button("Open from the Web…") { NSApp.sendAction(#selector(Commands.openAddress), to: nil, from: nil) }
                }
                .buttonStyle(.glass)
            }
        }
    }
}
