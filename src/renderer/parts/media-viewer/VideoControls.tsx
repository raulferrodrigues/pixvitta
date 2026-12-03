import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { useGT } from "gt-react";
import { Maximize, Pause, Play, Volume1, Volume2, VolumeX } from "lucide-react";
import { VIDEO_SEEK_SECONDS } from "../../app/useAppLifecycle";
import { useViewerStore } from "../../state/ViewerStoreProvider";
import { classNames } from "../../ui/classNames";
import "./video-controls.css";

const IDLE_FADE_MS = 1200;
const VIDEO_EVENTS = ["play", "pause", "ended", "emptied", "durationchange", "loadedmetadata", "progress", "timeupdate", "seeking", "seeked", "volumechange"] as const;

function readVideo(video: HTMLVideoElement) {
  const duration = Number.isFinite(video.duration) ? video.duration : 0;
  let bufferedEnd = 0;
  for (let index = 0; index < video.buffered.length; index += 1) {
    if (video.buffered.start(index) <= video.currentTime) bufferedEnd = video.buffered.end(index);
  }
  return { isPaused: video.paused, currentTime: video.currentTime, duration, bufferedEnd, volume: video.volume, isMuted: video.muted };
}

function formatTime(seconds: number) {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

function togglePlayback(video: HTMLVideoElement) {
  if (video.paused) void video.play().catch(() => undefined);
  else video.pause();
}

// Follows the video's playback, and while it plays and the bar shows, follows
// the playhead every frame so the progress bar moves smoothly. It reads the
// video before paint, so a new video never shows the last one's state.
function useVideoState(video: HTMLVideoElement, isShown: boolean) {
  const [state, setState] = useState(() => readVideo(video));
  const followsFrames = isShown && !state.isPaused;
  useLayoutEffect(() => {
    const update = () => setState(readVideo(video));
    update();
    for (const name of VIDEO_EVENTS) video.addEventListener(name, update);
    return () => { for (const name of VIDEO_EVENTS) video.removeEventListener(name, update); };
  }, [video]);
  useEffect(() => {
    if (!followsFrames) return;
    let frame = 0;
    const tick = () => { setState(readVideo(video)); frame = requestAnimationFrame(tick); };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [followsFrames, video]);
  return state;
}

// The bar shows while the pointer moves over the video's area and fades after a
// short idle. Resting on the bar itself keeps it up; leaving the area hides it.
function usePointerActivity(area: HTMLElement | null, bar: HTMLElement | null) {
  const [isActive, setIsActive] = useState(true);
  useEffect(() => {
    if (!area) return;
    let timer: number | undefined;
    const wake = (event?: PointerEvent) => {
      window.clearTimeout(timer);
      setIsActive(true);
      if (event && bar?.contains(event.target as Node)) return;
      timer = window.setTimeout(() => setIsActive(false), IDLE_FADE_MS);
    };
    const leave = () => { window.clearTimeout(timer); setIsActive(false); };
    wake();
    area.addEventListener("pointermove", wake);
    area.addEventListener("pointerdown", wake);
    area.addEventListener("pointerleave", leave);
    return () => {
      window.clearTimeout(timer);
      area.removeEventListener("pointermove", wake);
      area.removeEventListener("pointerdown", wake);
      area.removeEventListener("pointerleave", leave);
    };
  }, [area, bar]);
  return isActive;
}

// Playback controls drawn over a video. Render it beside the <video>, in the
// positioned element that frames it: that element is the area whose pointer
// activity reveals the bar, and clicking the video there plays or pauses it.
export function VideoControls({ video }: { video: HTMLVideoElement }) {
  const gt = useGT();
  const toggleFullscreen = useViewerStore((state) => state.toggleFullscreen);
  const [bar, setBar] = useState<HTMLDivElement | null>(null);
  const [isScrubbing, setIsScrubbing] = useState(false);
  // Scrubbing pauses the video, but the bar keeps showing it as playing.
  const [resumesAfterScrub, setResumesAfterScrub] = useState(false);
  const isActive = usePointerActivity(video.parentElement, bar);
  const state = useVideoState(video, isActive || isScrubbing);
  const isPaused = state.isPaused && !resumesAfterScrub;
  const isRevealed = isActive || isScrubbing || isPaused;

  useEffect(() => {
    const onClick = () => togglePlayback(video);
    video.addEventListener("click", onClick);
    return () => video.removeEventListener("click", onClick);
  }, [video]);

  const audibleVolume = state.isMuted ? 0 : state.volume;
  const VolumeIcon = audibleVolume === 0 ? VolumeX : audibleVolume < 0.5 ? Volume1 : Volume2;

  function scrub(isStarting: boolean) {
    if (isStarting) {
      setResumesAfterScrub(!video.paused);
      video.pause();
    } else {
      // A scrub to the very end stops there, as playing would restart it.
      if (resumesAfterScrub && !video.ended) void video.play().catch(() => undefined);
      setResumesAfterScrub(false);
    }
    setIsScrubbing(isStarting);
  }

  function setVolume(fraction: number) {
    video.volume = fraction;
    video.muted = fraction === 0;
  }

  function toggleMute() {
    if (video.muted || video.volume === 0) {
      if (video.volume === 0) video.volume = 1;
      video.muted = false;
    } else {
      video.muted = true;
    }
  }

  return (
    <div className={classNames("video-controls", isRevealed && "is-revealed")} data-testid="video-controls">
      {/* Keep focus where it is on click, so Space keeps driving the viewer. */}
      <div ref={setBar} className="video-controls-bar" onMouseDown={(event) => event.preventDefault()}>
        <div className="video-controls-row">
          <ControlButton label={isPaused ? gt("Play") : gt("Pause")} onClick={() => togglePlayback(video)} testId="video-controls-play">
            {isPaused ? <Play size={18} fill="currentColor" aria-hidden /> : <Pause size={18} fill="currentColor" aria-hidden />}
          </ControlButton>
          <div className="video-controls-volume">
            <ControlButton label={audibleVolume === 0 ? gt("Unmute") : gt("Mute")} onClick={toggleMute}>
              <VolumeIcon size={18} aria-hidden />
            </ControlButton>
            <Slider className="video-controls-volume-slider" label={gt("Volume")} value={audibleVolume} valueText={`${Math.round(audibleVolume * 100)}%`} keyStep={0.05} onChange={setVolume} />
          </div>
          {/* The seek slider names the time for assistive tech; this text
              changes too often to sit in the viewer's live region. */}
          <span className="video-controls-time" data-testid="video-controls-time" aria-hidden>
            {formatTime(state.currentTime)}
            <span className="video-controls-duration"> / {formatTime(state.duration)}</span>
          </span>
          <ControlButton label={gt("Toggle fullscreen")} onClick={() => void toggleFullscreen()} className="video-controls-end">
            <Maximize size={17} aria-hidden />
          </ControlButton>
        </div>
        <Slider
          className="video-controls-seek"
          label={gt("Seek")}
          value={state.duration > 0 ? state.currentTime / state.duration : 0}
          buffered={state.duration > 0 ? state.bufferedEnd / state.duration : 0}
          valueText={`${formatTime(state.currentTime)} / ${formatTime(state.duration)}`}
          keyStep={state.duration > 0 ? VIDEO_SEEK_SECONDS / state.duration : 0}
          preview={state.duration > 0 ? (fraction) => formatTime(fraction * state.duration) : undefined}
          onChange={(fraction) => { if (state.duration > 0) video.currentTime = fraction * state.duration; }}
          onScrub={state.duration > 0 ? scrub : undefined}
          testId="video-controls-seek"
        />
      </div>
    </div>
  );
}

type ControlButtonProps = { label: string; onClick(): void; className?: string; testId?: string; children: ReactNode };

function ControlButton({ label, onClick, className, testId, children }: ControlButtonProps) {
  return (
    <button type="button" className={classNames("video-controls-button", className)} aria-label={label} data-testid={testId} onClick={onClick}>
      {children}
    </button>
  );
}

type SliderProps = {
  label: string;
  value: number;
  valueText: string;
  // How far Up and Down move it. Left and Right stay with navigation.
  keyStep: number;
  buffered?: number;
  className: string;
  testId?: string;
  // Names the point under the pointer, shown in a bubble above the track.
  preview?: (fraction: number) => string;
  onChange(fraction: number): void;
  onScrub?(isStarting: boolean): void;
};

// A horizontal track that follows the pointer while it is pressed. It shows
// the dragged position right away, before the video catches up with it.
function Slider({ label, value, valueText, keyStep, buffered, className, testId, preview, onChange, onScrub }: SliderProps) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const [dragValue, setDragValue] = useState<number | null>(null);
  const [hoverValue, setHoverValue] = useState<number | null>(null);
  const shownValue = Math.min(1, Math.max(0, dragValue ?? value));

  function fractionAt(event: ReactPointerEvent) {
    const rect = trackRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0) return 0;
    return Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
  }

  function press(event: ReactPointerEvent<HTMLDivElement>) {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const fraction = fractionAt(event);
    onScrub?.(true);
    setDragValue(fraction);
    onChange(fraction);
  }

  function move(event: ReactPointerEvent<HTMLDivElement>) {
    const fraction = fractionAt(event);
    setHoverValue(fraction);
    if (dragValue === null) return;
    setDragValue(fraction);
    onChange(fraction);
  }

  function release() {
    if (dragValue === null) return;
    setDragValue(null);
    onScrub?.(false);
  }

  function step(event: ReactKeyboardEvent) {
    const delta = event.key === "ArrowUp" ? keyStep : event.key === "ArrowDown" ? -keyStep : 0;
    if (delta === 0) return;
    event.preventDefault();
    event.stopPropagation();
    onChange(Math.min(1, Math.max(0, value + delta)));
  }

  return (
    <div
      className={classNames("video-slider", dragValue !== null && "is-dragging", className)}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(shownValue * 100)}
      aria-valuetext={valueText}
      data-testid={testId}
      onPointerDown={press}
      onPointerMove={move}
      onPointerUp={release}
      onPointerCancel={release}
      onLostPointerCapture={release}
      onPointerLeave={() => setHoverValue(null)}
      onKeyDown={step}
    >
      <div ref={trackRef} className="video-slider-track">
        {buffered !== undefined ? <div className="video-slider-buffered" style={{ width: `${Math.min(1, buffered) * 100}%` }} /> : null}
        <div className="video-slider-fill" style={{ width: `${shownValue * 100}%` }} />
        <div className="video-slider-thumb" style={{ left: `${shownValue * 100}%` }} />
      </div>
      {preview && (dragValue ?? hoverValue) !== null ? (
        <div className="video-slider-preview" aria-hidden style={{ "--at": `${(dragValue ?? hoverValue ?? 0) * 100}%` } as CSSProperties}>{preview(dragValue ?? hoverValue ?? 0)}</div>
      ) : null}
    </div>
  );
}
