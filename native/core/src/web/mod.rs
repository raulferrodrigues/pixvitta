//! Web sources: the providers, and the machinery that sends their requests
//! within each site's limits. A port of the Electron app's `requestBroker`,
//! `resourceCache`, `providerRuntime` and web providers;
//! `docs/request-broker-plan.md` explains the rules they keep.
//!
//! All of it runs on one thread, on a single-threaded tokio runtime inside a
//! `LocalSet`, so nothing here locks. From the bottom up:
//!
//! - `transport` sends one request. Only the broker holds one.
//! - `broker` decides when: one request at a time per policy, a pause after
//!   each, and a full stop at the first HTTP 429.
//! - `cache` keeps downloaded files for as long as the app runs.
//! - `acquire` shares the work for one resource among everyone who wants it,
//!   and drops it when nobody does.
//! - `viewing` keeps what is on screen, and what is likely to be next, coming.
//! - `account` holds the sign-in that ExHentai needs.
//! - `browsers` finds that sign-in in the user's browser.
//! - `four_chan`, `e_hentai` and `nhentai` know the sites.
//! - `service` runs the thread, for the ones that are not on it.

pub mod account;
pub mod acquire;
pub mod broker;
#[cfg(target_os = "linux")]
pub mod browsers;
pub mod cache;
pub mod e_hentai;
#[cfg(test)]
pub mod fake;
pub mod four_chan;
pub mod nhentai;
pub mod service;
pub mod source;
pub mod transport;
pub mod viewing;

/// Says who is asking, as every one of these sites wants to know.
pub const USER_AGENT: &str = concat!(
    "Pixvitta media viewer (+",
    "https://github.com/raulferrodrigues/pixvitta",
    ")"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Not a complete address of something the provider can open.
    InvalidLocation,
    /// No provider takes the address.
    UnsupportedLocation,
    NotFound,
    /// The site asked for fewer requests, short of refusing them.
    RateLimited,
    /// The site can't be reached, or answered with an error.
    Unavailable,
    InvalidResponse,
    NoMedia,
    /// The site is only for people with an account, and nobody is signed in
    /// or the site didn't take the account.
    SignInRequired,
    /// Nobody wants the result any more.
    Cancelled,
    /// A site refused a request for coming too soon. Nothing is sent again
    /// until the app restarts.
    Halted,
    /// Another running copy of the app uses the web. Two of them would send
    /// twice what a site allows.
    Busy,
}

#[derive(Clone, Debug)]
pub struct Error {
    pub kind: ErrorKind,
    /// For logs. The UI words its own from the kind.
    pub message: String,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Error {
        Error {
            kind,
            message: message.into(),
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Unavailable, message)
    }

    pub fn invalid_response(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::InvalidResponse, message)
    }

    pub fn cancelled() -> Error {
        Error::new(ErrorKind::Cancelled, "the request is no longer needed")
    }

    pub fn halted() -> Error {
        Error::new(ErrorKind::Halted, "requests are halted until the app restarts")
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
