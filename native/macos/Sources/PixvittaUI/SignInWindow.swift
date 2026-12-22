import AppKit
import WebKit

/// The E-Hentai forums' own page, for the user to sign in on. The window
/// closes once they have, having told the viewer; or they close it. The page
/// keeps nothing on this Mac.
@MainActor
final class SignInWindow: NSWindow, WKNavigationDelegate, WKUIDelegate, WKHTTPCookieStoreObserver {
    private let viewer: Viewer
    private let page: WKWebView
    /// Where the fake web answers, when testing.
    private let testPort = ProcessInfo.processInfo.environment["PIXVITTA_TEST_WEB_PORT"]

    init(viewer: Viewer) {
        self.viewer = viewer
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        page = WKWebView(frame: .zero, configuration: configuration)
        super.init(contentRect: CGRect(x: 0, y: 0, width: 960, height: 760),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        title = "Sign In to E-Hentai Forums"
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
        minSize = CGSize(width: 640, height: 500)
        page.navigationDelegate = self
        page.uiDelegate = self
        configuration.websiteDataStore.httpCookieStore.add(self)
        contentView = page
        center()
        let forums = testPort.map { "http://127.0.0.1:\($0)/forums.e-hentai.org/" } ?? "https://forums.e-hentai.org/"
        page.load(URLRequest(url: URL(string: forums)!))
    }

    private func isAllowed(_ url: URL?) -> Bool {
        guard let url, let host = url.host() else { return false }
        if testPort != nil { return host == "127.0.0.1" }
        return url.scheme == "https" && ["forums.e-hentai.org", "e-hentai.org", "exhentai.org"].contains(host)
    }

    /// The window is for signing in, not for browsing.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        let whole = action.targetFrame?.isMainFrame ?? true
        return !whole || isAllowed(action.request.url) ? .allow : .cancel
    }

    /// A link that would open a window opens in this one.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if isAllowed(action.request.url) { webView.load(action.request) }
        return nil
    }

    func cookiesDidChange(in store: WKHTTPCookieStore) {
        Task {
            let cookies = await store.allCookies()
            // There can be several of one name. The viewer knows a good one.
            let values = { name in cookies.filter { $0.name == name }.map(\.value) }
            for member in values("ipb_member_id") {
                for hash in values("ipb_pass_hash") where isVisible && viewer.signIn(memberID: member, passHash: hash) {
                    return close()
                }
            }
        }
    }
}
