import SwiftUI

extension Glass {
    /// Dark enough for white text over a bright picture.
    static let overMedia = Glass.regular.tint(.black.opacity(0.4))
}

/// Whether the user has asked the system for less motion. Fades then take no
/// time, and scrolling jumps.
@MainActor
enum Motion {
    static var isReduced: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    static func duration(_ seconds: Double) -> Double { isReduced ? 0 : seconds }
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
    /// One of the sliders has the keyboard's focus.
    var focused = false
    /// There is room for the time.
    var wide = true
    /// The window is in full screen.
    var fullScreen = false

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
/// bar, the volume, looping and full screen. The volume and mute are settings,
/// so the player follows those.
struct VideoControls: View {
    let viewer: Viewer
    let player: Player
    let state: VideoControlsState
    // As in RecentRow: what `@State` and `@FocusState` stand for.
    private let volumeHovered = State(initialValue: false)
    private let volumeHeld = State(initialValue: false)
    private let focus = FocusState<Part?>()

    private enum Part { case seek, volume }

    private var showsPaused: Bool { player.paused && !state.resumes }

    var body: some View {
        HStack(spacing: 10) {
            button(showsPaused ? "play.fill" : "pause.fill", showsPaused ? "Play" : "Pause") {
                player.setPaused(!player.paused)
            }
            .font(.system(size: 17))
            // Before the seek bar, which gives way for the slider: the mute
            // button stays under the pointer.
            volume
            // A small video in continuous scroll has no room for the time.
            if state.wide { Text(time(player.position)) }
            seekBar
            if state.wide { Text(time(player.duration)).opacity(0.8) }
            button("repeat", viewer.looping ? "Don’t Loop" : "Loop") { viewer.looping.toggle() }
                .opacity(viewer.looping ? 1 : 0.45)
            button(state.fullScreen ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                   state.fullScreen ? "Exit Full Screen" : "Enter Full Screen") {
                NSApp.sendAction(#selector(NSWindow.toggleFullScreen), to: nil, from: nil)
            }
        }
        .controlSize(.small)
        .font(.system(size: 12, weight: .medium).monospacedDigit())
        // Not the system's label colours, which fade into a bright video.
        .foregroundStyle(.white)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .glassEffect(.overMedia, in: .capsule)
        .onChange(of: focus.wrappedValue) { _, part in state.focused = part != nil }
    }

    private var seekBar: some View {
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
        .focused(focus.projectedValue, equals: .seek)
        .steps(of: viewer) { player.seek(by: $0 * 5) }
        .modifier(TimeUnderPointer(duration: player.duration, held: state.scrubbing ? player.position : nil, text: time))
    }

    /// The mute button, which the slider slides out from.
    private var volume: some View {
        let out = volumeHovered.wrappedValue || volumeHeld.wrappedValue || focus.wrappedValue == .volume
        return HStack(spacing: 0) {
            button(volumeSymbol, silent ? "Unmute" : "Mute") {
                // As it was, before the volume changes it.
                let silent = silent
                if viewer.settings.video_volume == 0 { viewer.change(\.video_volume, to: 1) }
                viewer.change(\.video_muted, to: !silent)
            }
            Slider(value: Binding { silent ? 0 : viewer.settings.video_volume } set: { setVolume($0) }, in: 0...1) {
                volumeHeld.wrappedValue = $0
            }
            .frame(width: 72)
            .accessibilityLabel("Volume")
            .focused(focus.projectedValue, equals: .volume)
            .steps(of: viewer) { setVolume((silent ? 0 : viewer.settings.video_volume) + $0 * 0.05) }
            .padding(.leading, 6)
            .frame(width: out ? 78 : 0, alignment: .leading)
            .clipped()
            .opacity(out ? 1 : 0)
        }
        .contentShape(.rect)
        .onHover { volumeHovered.wrappedValue = $0 }
        .animation(.easeOut(duration: Motion.duration(0.16)), value: out)
    }

    private func setVolume(_ volume: Double) {
        let volume = min(max(volume, 0), 1)
        viewer.change(\.video_volume, to: volume)
        viewer.change(\.video_muted, to: volume == 0)
    }

    private var silent: Bool { viewer.settings.video_muted || viewer.settings.video_volume == 0 }

    private var volumeSymbol: String {
        silent ? "speaker.slash.fill" : viewer.settings.video_volume < 0.5 ? "speaker.wave.1.fill" : "speaker.wave.2.fill"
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

private extension View {
    /// Takes the up and down arrows of a slider that has the focus, as steps
    /// of 1 and -1. Left and right still go to another file.
    func steps(of viewer: Viewer, _ step: @escaping (Double) -> Void) -> some View {
        onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow]) { press in
            switch press.key {
            case .upArrow: step(1)
            case .downArrow: step(-1)
            default: viewer.step(press.key == .rightArrow ? 1 : -1)
            }
            return .handled
        }
    }
}

/// Says over the seek bar which time the pointer is at.
private struct TimeUnderPointer: ViewModifier {
    let duration: Double
    /// The time the bar is dragged to. A drag doesn't move the pointer, as far
    /// as hovering is concerned.
    let held: Double?
    let text: (Double) -> String
    private let pointer = State<Double?>(initialValue: nil)
    /// Half a slider's knob, which can't go past the ends of its track.
    private static let inset = 7.0

    func body(content: Content) -> some View {
        content
            .onContinuousHover { phase in
                if case .active(let point) = phase { pointer.wrappedValue = point.x } else { pointer.wrappedValue = nil }
            }
            .overlay {
                GeometryReader { area in
                    let track = max(1, area.size.width - 2 * Self.inset)
                    if duration > 0, let x = held.map({ Self.inset + $0 / duration * track }) ?? pointer.wrappedValue {
                        let part = min(max((x - Self.inset) / track, 0), 1)
                        Text(text(part * duration))
                            .font(.system(size: 11, weight: .semibold).monospacedDigit())
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(.black.opacity(0.8), in: .capsule)
                            .fixedSize()
                            .position(x: x, y: -20)
                    }
                }
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            }
    }
}

/// Says that a click plays a video in the column. The click itself is the
/// stage's; `play` is for VoiceOver.
struct PlayMark: View {
    let play: () -> Void

    var body: some View {
        GeometryReader { area in
            Image(systemName: "play.fill")
                .font(.system(size: area.size.width * 0.36))
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
            .glassEffect(.overMedia, in: .circle)
            .accessibilityElement()
            .accessibilityLabel("Play")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction(.default, play)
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
    private let last = State(initialValue: (text: "", isError: false))

    private var shown: (text: String, isError: Bool) {
        if let error = viewer.error { return (error, true) }
        if let notice = viewer.notice { return (notice, false) }
        return last.wrappedValue
    }

    var body: some View {
        HStack(spacing: 10) {
            if shown.isError { Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow) }
            Text(shown.text).lineLimit(2)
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
            if text != nil { last.wrappedValue = shown }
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
            ContentUnavailableView {
                Label("Can’t Show This File", systemImage: "exclamationmark.triangle")
            } description: {
                Text(problem)
            } actions: {
                if viewer.canStep(1) { Button("Next") { viewer.step(1) }.buttonStyle(.glass) }
            }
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
