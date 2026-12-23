pragma Singleton
import QtQuick

// The Electron app's colours (src/renderer/styles).
QtObject {
    readonly property color background: "#101214"
    readonly property color panel: "#20272b"
    readonly property color panelHover: "#2b3439"
    readonly property color text: "#f3f6f7"
    readonly property color heading: "#f4f7f8"
    readonly property color muted: "#b8c2c7"
    readonly property color section: "#8fa0a8"
    readonly property color empty: "#8f9ba1"
    readonly property color state: "#c8d0d4"
    readonly property color accent: "#8cd7ff"
    readonly property color alert: "#fca5a5"
    readonly property color dev: "#7c3aed"
    // Around a highlight, and behind the main button, with glow effects on.
    readonly property color glow: "#2e8cd7ff"
    readonly property color glowStrong: "#8c8cd7ff"

    readonly property color border: "#1affffff"
    readonly property color borderSubtle: "#12ffffff"
    // Behind controls that float over media. The Electron app blurs what is
    // behind them; these are a little more opaque instead.
    readonly property color overlay: "#d9101214"
    readonly property color popup: "#17191b"
    readonly property color highlight: "#14ffffff"

    readonly property color control: "#263038"
    readonly property color controlMuted: "#9420272b"
    readonly property color controlBorder: "#52636c"

    readonly property color tileBorder: "#3a444a"
    readonly property color tileBorderHover: "#68777f"
    readonly property color recent: "#181e22"
    readonly property color recentHover: "#222b30"
    readonly property color recentBorder: "#303a40"
    readonly property color recentText: "#edf3f5"
    readonly property color recentPath: "#91a0a7"
    readonly property color scrollbar: "#6a747a"
    readonly property color scrollbarHover: "#8a969d"

    readonly property int topBarHeight: 44
    // How long controls stay after the pointer leaves, and how they go.
    readonly property int revealTime: 1200
    readonly property int fadeTime: 480
}
