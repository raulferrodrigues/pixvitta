//! What a provider gives for an address: the items there, and how to get
//! each one's file when it is wanted.

use super::account::Account;
use super::acquire::{Acquisitions, Io};
use super::broker::{Broker, Policy, Priority};
use super::cache::{Cache, CachedFile};
use super::e_hentai::{self, EHentai};
use super::four_chan::FourChan;
use super::nhentai::NHentai;
use super::transport::{Request, Response};
use super::viewing::Viewing;
use super::{Error, ErrorKind, Result};
use crate::sniff::Kind;
use futures_util::future::LocalBoxFuture;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

pub struct Item {
    /// Names the item in its source, also after a refresh.
    pub key: String,
    /// What to call it, and its file when it is saved.
    pub name: String,
    pub kind: Kind,
    /// In pixels, if the site says.
    pub size: Option<(u32, u32)>,
}

pub struct Loaded {
    pub provider: &'static str,
    /// The address, always written the same way for the same source.
    pub location: String,
    pub title: String,
    /// The site, and how much is there, such as "/g/ · 4chan".
    pub origin: String,
    /// Whether the site is fine with fetching everything there is.
    pub can_download_all: bool,
    pub items: Vec<Item>,
    /// The item to show first.
    pub selected: usize,
    pub viewing: Rc<Viewing>,
}

/// The resources of one loaded source, by item. The keys say which work is
/// the same; `Io` does the rest.
pub trait Source {
    fn count(&self) -> usize;
    fn media_key(&self, index: usize) -> String;
    fn load_media(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>>;
    /// None if the item has no thumbnail.
    fn thumbnail_key(&self, index: usize) -> Option<String>;
    fn load_thumbnail(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>>;
    fn load_link(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<String>>;
}

pub trait Provider {
    /// Whether an address is on this provider's site, even if it is not one
    /// it can open.
    fn matches(&self, url: &Url) -> bool;
    /// `refresh` asks for what is there now, not what was there before.
    fn load(&self, location: String, refresh: bool) -> LocalBoxFuture<'static, Result<Loaded>>;
}

/// Everything about the web, for as long as the app runs.
pub struct Web {
    broker: Broker,
    providers: Vec<Box<dyn Provider>>,
}

impl Web {
    pub fn new(broker: Broker, cache: Cache, account: Arc<Account>) -> Web {
        let acquisitions = Acquisitions::new(broker.clone(), Rc::new(cache));
        let providers: Vec<Box<dyn Provider>> = vec![
            Box::new(EHentai::new(&e_hentai::E_HENTAI, account.clone(), broker.clone(), acquisitions.clone())),
            Box::new(EHentai::new(&e_hentai::EX_HENTAI, account, broker.clone(), acquisitions.clone())),
            Box::new(FourChan::new(broker.clone(), acquisitions.clone())),
            Box::new(NHentai::new(broker.clone(), acquisitions)),
        ];
        Web { broker, providers }
    }

    pub async fn load(&self, location: &str, refresh: bool) -> Result<Loaded> {
        let location = location.trim();
        let url = Url::parse(location).map_err(|_| Error::new(ErrorKind::InvalidLocation, "not an address"))?;
        let provider = self.providers.iter().find(|provider| provider.matches(&url));
        let provider =
            provider.ok_or_else(|| Error::new(ErrorKind::UnsupportedLocation, "no provider for this address"))?;
        provider.load(location.to_string(), refresh).await
    }

    /// Ends every request, now and later. For when the app quits.
    pub fn halt(&self) {
        self.broker.halt();
    }
}

/// Whether a location is an address on the web, and not a path.
pub fn is_web_location(location: &str) -> bool {
    let location = location.trim();
    ["https://", "http://"].iter().any(|scheme| {
        location
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// An https address with nothing unusual about where it leads: no port, user
/// or password.
pub fn plain_https(url: &Url) -> bool {
    url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none()
}

pub fn is_number(text: &str) -> bool {
    !text.starts_with('0') && !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

pub const API_TIMEOUT: Duration = Duration::from_secs(15);
pub const FILE_TIMEOUT: Duration = Duration::from_secs(60);

pub const fn policy(id: &'static str, milliseconds: u64) -> Policy {
    Policy {
        id,
        delay: Duration::from_millis(milliseconds),
    }
}

/// A request for JSON that opens a source, so the user is waiting for it.
/// `check` looks at the response before it is read.
pub async fn request_json<T: 'static>(
    broker: &Broker,
    policy: Policy,
    request: Request,
    check: impl FnOnce(&Response) -> Result<()> + 'static,
    parse: impl FnOnce(serde_json::Value) -> Result<T> + 'static,
) -> Result<T> {
    let options = super::broker::Options {
        policy,
        request,
        timeout: API_TIMEOUT,
        guard: None,
    };
    let handle = |response: Response| async move {
        check(&response)?;
        let payload = serde_json::from_slice(&response.bytes().await?);
        parse(payload.map_err(|_| Error::invalid_response("the answer was not JSON"))?)
    };
    broker.request(options, Priority::High, || true, handle).1.await
}

/// What an image's extension or MIME type may be, as (extension, MIME type).
/// The first extension of a type is the one to save it with.
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
];
const VIDEO_TYPES: &[(&str, &str)] = &[
    ("mp4", "video/mp4"),
    ("m4v", "video/x-m4v"),
    ("mov", "video/quicktime"),
    ("webm", "video/webm"),
    ("ogv", "video/ogg"),
    ("ogg", "video/ogg"),
];

pub fn is_image_name(name: &str) -> bool {
    let extension = Path::new(name).extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| IMAGE_TYPES.iter().any(|known| known.0.eq_ignore_ascii_case(extension)))
}

/// The MIME type of a response that holds media of a kind, or what is wrong
/// with it.
pub fn check_media(response: &Response, kind: Kind) -> Result<String> {
    if !response.ok() {
        return Err(Error::unavailable(format!(
            "the site returned {} for a file",
            response.status
        )));
    }
    let types = if kind == Kind::Image { IMAGE_TYPES } else { VIDEO_TYPES };
    let content_type = response.content_type().unwrap_or_default();
    if types.iter().any(|known| known.1 == content_type) {
        Ok(content_type)
    } else {
        Err(Error::invalid_response(format!(
            "the site sent {content_type:?} for a file"
        )))
    }
}

/// A file's name with the extension of the type its site gave it, if the name
/// says something else.
pub fn name_for_type(name: &str, content_type: &str) -> String {
    let types = || IMAGE_TYPES.iter().chain(VIDEO_TYPES);
    let Some((extension, _)) = types().find(|known| known.1 == content_type) else {
        return name.to_string();
    };
    let path = Path::new(name);
    let named = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    let known = types().find(|known| known.0.eq_ignore_ascii_case(named));
    if known.is_some_and(|known| known.1 == content_type) {
        return name.to_string();
    }
    path.with_extension(extension).to_string_lossy().into_owned()
}

/// The text in a piece of HTML, on one line. None if there is none.
pub fn text_of_html(html: &str) -> Option<String> {
    let fragment = scraper::Html::parse_fragment(html);
    let text = fragment.root_element().text().collect::<Vec<_>>().join(" ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}
