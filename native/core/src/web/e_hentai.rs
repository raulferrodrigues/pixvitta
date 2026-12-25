//! E-Hentai and ExHentai galleries: the same site twice, except that ExHentai
//! is only for people with an account. The API gives the title and the number
//! of pages. An image takes up to three requests more: the index page it is
//! on, which others share, its own page, and the file.
//! `docs/e-hentai-provider.md` has the site's rules.

use super::account::{self, Access, Account};
use super::acquire::{Acquisitions, Io};
use super::broker::{Broker, Guard, Options, Policy, Priority};
use super::cache::CachedFile;
use super::source::{self, Item, Loaded, Provider, Source};
use super::transport::{Request, Response};
use super::viewing::Viewing;
use super::{Error, ErrorKind, Result};
use crate::sniff::Kind;
use futures_util::future::LocalBoxFuture;
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use url::Url;

#[derive(Debug, PartialEq, Eq)]
pub struct Site {
    id: &'static str,
    name: &'static str,
    host: &'static str,
    origin: &'static str,
    api_url: &'static str,
    /// Another host with images and thumbnails, besides those both share.
    asset_host: Option<&'static str>,
    needs_account: bool,
}

pub const E_HENTAI: Site = Site {
    id: "e-hentai",
    name: "E-Hentai",
    host: "e-hentai.org",
    origin: "https://e-hentai.org",
    api_url: "https://api.e-hentai.org/api.php",
    asset_host: None,
    needs_account: false,
};

pub const EX_HENTAI: Site = Site {
    id: "exhentai",
    name: "ExHentai",
    host: "exhentai.org",
    origin: "https://exhentai.org",
    api_url: "https://s.exhentai.org/api.php",
    asset_host: Some("s.exhentai.org"),
    needs_account: true,
};

/// How many image pages an index page has. People with an account can change
/// it, so ExHentai's first index page says.
const INDEX_PAGE_SIZE: usize = 20;
/// Far more pages than a gallery can have.
const MAX_PAGES: u64 = 100_000;

// The sites share their servers, so they share these too.
const API_POLICY: Policy = source::policy("e-hentai:api", 5000);
const PAGES_POLICY: Policy = source::policy("e-hentai:pages", 1000);
const IMAGES_POLICY: Policy = source::policy("e-hentai:images", 2000);
const THUMBNAILS_POLICY: Policy = source::policy("e-hentai:thumbnails", 200);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    site: &'static Site,
    gallery: u64,
    token: String,
    page_url: String,
}

/// The page of one image, as its gallery's index gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ImagePage {
    url: String,
    token: String,
    thumbnail: Option<Thumbnail>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Thumbnail {
    url: String,
    /// The part of the file to show, if it holds the thumbnails of several
    /// pages.
    crop: Option<Crop>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Crop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

pub struct EHentai {
    site: &'static Site,
    account: Arc<Account>,
    broker: Broker,
    acquisitions: Acquisitions,
    /// Whether the site has said that enough images were viewed. It lasts
    /// until the app restarts, for every gallery.
    limit_reached: Rc<Cell<bool>>,
}

impl EHentai {
    pub fn new(site: &'static Site, account: Arc<Account>, broker: Broker, acquisitions: Acquisitions) -> EHentai {
        EHentai {
            site,
            account,
            broker,
            acquisitions,
            limit_reached: Rc::default(),
        }
    }
}

impl Provider for EHentai {
    fn matches(&self, url: &Url) -> bool {
        url.host_str() == Some(self.site.host)
    }

    fn load(&self, location: String, _refresh: bool) -> LocalBoxFuture<'static, Result<Loaded>> {
        let (broker, acquisitions) = (self.broker.clone(), self.acquisitions.clone());
        let (site, account) = (self.site, self.account.clone());
        let limit_reached = self.limit_reached.clone();
        Box::pin(async move {
            let reference = parse_url(site, &location)
                .ok_or_else(|| Error::new(ErrorKind::InvalidLocation, "not the address of a gallery"))?;
            let access = if site.needs_account { Some(account.access()?) } else { None };
            let connection = Connection { site, access };
            // Its size says how to ask for the others, and an account the
            // site doesn't take shows here first.
            let first = match site.needs_account {
                true => fetch_first_index(&broker, &connection, &reference).await?,
                false => BTreeMap::new(),
            };
            let (title, count) = fetch_metadata(&broker, &connection, &reference).await?;
            let digits = count.to_string().len().max(3);
            let items = (1..=count).map(|number| Item {
                key: format!("{}:page:{number}", reference.gallery),
                name: format!("Page {number:0digits$}"),
                kind: Kind::Image,
                size: None,
            });
            Ok(Loaded {
                location: reference.page_url.clone(),
                title,
                origin: format!("{} · {count} pages", site.name),
                can_download_all: true,
                items: items.collect(),
                selected: 0,
                viewing: Viewing::new(
                    acquisitions,
                    Rc::new(Gallery(Rc::new(Open {
                        connection,
                        reference,
                        count,
                        index_page_size: if first.is_empty() { INDEX_PAGE_SIZE } else { first.len() },
                        pages: RefCell::new(first),
                        limit_reached,
                    }))),
                ),
            })
        })
    }
}

/// A site, as the user is allowed to see it.
#[derive(Clone)]
struct Connection {
    site: &'static Site,
    /// Some if the site needs an account.
    access: Option<Access>,
}

impl Connection {
    fn sign(&self, request: Request) -> Request {
        match &self.access {
            Some(access) => access.sign(request),
            None => request,
        }
    }

    /// Fails once the sign-in the gallery was opened with is over.
    fn check(&self) -> Result<()> {
        self.access.as_ref().map_or(Ok(()), Access::check)
    }

    fn guard(&self) -> Option<Guard> {
        self.access.as_ref().map(Access::guard)
    }

    /// For the site's own pages, which can also renew the account's cookie.
    /// Images come from other people's servers.
    fn check_page(&self, response: &Response) -> Result<()> {
        if let Some(access) = &self.access {
            access.note(response);
        }
        self.check_response(self.site.origin, response)
    }

    /// `url` is what was asked. A server that isn't ExHentai's never gets the
    /// account, so it can't refuse it.
    fn check_response(&self, url: &str, response: &Response) -> Result<()> {
        if self.access.is_some() && account::is_ex_hentai(url) {
            // Without an account that may come in, it sends people elsewhere.
            if matches!(response.status, 300..=399 | 401 | 403) {
                return Err(self.refused());
            }
        }
        if response.ok() {
            Ok(())
        } else {
            Err(Error::unavailable(format!("{} returned {}", self.site.name, response.status)))
        }
    }

    fn refused(&self) -> Error {
        account::required(format!("{} did not take the account", self.site.name))
    }

    /// The error for a page without what it should have. ExHentai answers
    /// people it doesn't let in with an empty page.
    fn empty(&self, message: &str) -> Error {
        match self.access {
            Some(_) => self.refused(),
            None => Error::invalid_response(message),
        }
    }
}

fn parse_url(site: &'static Site, location: &str) -> Option<Reference> {
    let url = Url::parse(location.trim()).ok()?;
    if !source::plain_https(&url)
        || url.origin().ascii_serialization() != site.origin
        || url.query().is_some_and(|query| !query.is_empty())
    {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
    let (route, gallery, token) = (parts.next()?, parts.next()?, parts.next()?);
    let hex = token.len() == 10 && token.bytes().all(|byte| byte.is_ascii_hexdigit());
    if route != "g" || !source::is_number(gallery) || !hex || parts.next().is_some() {
        return None;
    }
    let token = token.to_ascii_lowercase();
    let page_url = format!("{}/g/{gallery}/{token}/", site.origin);
    Some(Reference {
        site,
        gallery: gallery.parse().ok()?,
        token,
        page_url,
    })
}

/// The first index page of a gallery that needs an account.
async fn fetch_first_index(
    broker: &Broker,
    connection: &Connection,
    reference: &Reference,
) -> Result<BTreeMap<usize, ImagePage>> {
    let options = Options {
        policy: PAGES_POLICY,
        request: connection.sign(Request::get(&reference.page_url, "text/html")),
        timeout: source::API_TIMEOUT,
        guard: connection.guard(),
    };
    let (connection, reference) = (connection.clone(), reference.clone());
    let handle = move |response: Response| async move {
        if response.status == 404 {
            return Err(Error::new(ErrorKind::NotFound, "there is no such gallery"));
        }
        read_index(&connection, &reference, response).await
    };
    broker.request(options, Priority::High, || true, handle).1.await
}

/// The image pages in the answer to a request for an index page.
async fn read_index(
    connection: &Connection,
    reference: &Reference,
    response: Response,
) -> Result<BTreeMap<usize, ImagePage>> {
    connection.check_page(&response)?;
    let pages = parse_index(&response.text().await?, reference);
    match pages.is_empty() {
        true => Err(connection.empty("the index page has no image pages")),
        false => Ok(pages),
    }
}

/// A gallery's title and number of pages.
async fn fetch_metadata(broker: &Broker, connection: &Connection, reference: &Reference) -> Result<(String, usize)> {
    let body = json!({"method": "gdata", "gidlist": [[reference.gallery, reference.token]], "namespace": 1});
    let mut request = Request::get(connection.site.api_url, "application/json");
    request.json = Some(body.to_string());
    let options = Options {
        policy: API_POLICY,
        request: connection.sign(request),
        timeout: source::API_TIMEOUT,
        guard: connection.guard(),
    };
    let (connection, reference) = (connection.clone(), reference.clone());
    let handle = move |response: Response| async move {
        if response.status == 503 {
            return Err(Error::new(ErrorKind::RateLimited, "the site asked for fewer requests"));
        }
        connection.check_page(&response)?;
        let payload = serde_json::from_slice(&response.bytes().await?);
        parse_metadata(&reference, &payload.map_err(|_| connection.empty("the answer was not JSON"))?)
    };
    broker.request(options, Priority::High, || true, handle).1.await
}

fn parse_metadata(reference: &Reference, payload: &Value) -> Result<(String, usize)> {
    let entry = payload
        .get("gmetadata")
        .and_then(|entries| entries.get(0))
        .filter(|entry| entry.is_object());
    let entry = entry.ok_or_else(|| Error::invalid_response("no gallery in the answer"))?;
    if entry.get("error").is_some() {
        return Err(Error::new(ErrorKind::NotFound, "the gallery is not available"));
    }
    // The site writes the number as text.
    let count = entry
        .get("filecount")
        .and_then(|count| count.as_u64().or_else(|| count.as_str()?.parse().ok()));
    let count = count.filter(|count| (1..=MAX_PAGES).contains(count));
    let count = count.ok_or_else(|| Error::invalid_response("the number of pages is missing"))?;
    let title = entry
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty());
    Ok((
        title.map_or_else(|| format!("{} gallery {}", reference.site.name, reference.gallery), str::to_string),
        count as usize,
    ))
}

fn select<'a>(html: &'a Html, selector: &str) -> Option<ElementRef<'a>> {
    html.select(&Selector::parse(selector).expect("the selectors are valid"))
        .next()
}

/// The image pages an index page links to, by number. Only what is in the
/// grid counts: comments can link anywhere.
fn parse_index(html: &str, reference: &Reference) -> BTreeMap<usize, ImagePage> {
    let document = Html::parse_document(html);
    let links = Selector::parse("a[href]").expect("the selector is valid");
    let links = select(&document, "#gdt")
        .into_iter()
        .flat_map(|grid| grid.select(&links).collect::<Vec<_>>());
    links.filter_map(|link| parse_link(link, reference)).collect()
}

fn parse_link(link: ElementRef, reference: &Reference) -> Option<(usize, ImagePage)> {
    let url = Url::parse(&reference.page_url).ok()?.join(link.attr("href")?).ok()?;
    let ours = source::plain_https(&url) && url.origin().ascii_serialization() == reference.site.origin;
    if !ours || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.path().strip_prefix("/s/")?;
    let (token, page) = path.strip_suffix('/').unwrap_or(path).split_once('/')?;
    let number = page.strip_prefix(&reference.gallery.to_string())?.strip_prefix('-')?;
    let hex = !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !hex || !source::is_number(number) {
        return None;
    }
    let page = ImagePage {
        url: url.as_str().trim_end_matches('/').to_string(),
        token: token.to_ascii_lowercase(),
        thumbnail: parse_thumbnail(link, reference.site),
    };
    Some((number.parse().ok()?, page))
}

/// The thumbnail is the background of something in the link: a file of its
/// own, or a part of one that several pages share.
fn parse_thumbnail(link: ElementRef, site: &Site) -> Option<Thumbnail> {
    let styles = link
        .descendants()
        .filter_map(ElementRef::wrap)
        .filter_map(|element| element.attr("style"));
    let (style, start) = styles
        .filter_map(|style| Some((style, style.to_ascii_lowercase().find("url(")?)))
        .next()?;
    let (raw, position) = style[start + 4..].split_once(')')?;
    let raw = raw.trim().trim_matches(['"', '\'']);
    let url = Url::parse(raw).ok()?;
    if !source::plain_https(&url) || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let host = url.host_str()?;
    if host == "ehgt.org" || Some(host) == site.asset_host {
        return Some(Thumbnail {
            url: url.into(),
            crop: None,
        });
    }
    if !host.ends_with(".hath.network") {
        return None;
    }
    let pixels = |name: &str| {
        let declaration = |part: &str| {
            let (property, value) = part.split_once(':')?;
            let value = value.trim().to_ascii_lowercase();
            property
                .trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.strip_suffix("px")?.parse().ok())?
        };
        style.split(';').find_map(declaration).filter(|side: &u32| *side > 0)
    };
    // "-200px 0 no-repeat": how far the file is moved behind the opening.
    let mut position = position.split(';').next()?.split_whitespace();
    let mut offset = || {
        let part = position.next()?.to_ascii_lowercase();
        let offset: i32 = part.strip_suffix("px").unwrap_or(&part).parse().ok()?;
        (offset <= 0).then(|| offset.unsigned_abs())
    };
    let crop = Crop {
        x: offset()?,
        y: offset()?,
        width: pixels("width")?,
        height: pixels("height")?,
    };
    let whole = position.next()?.eq_ignore_ascii_case("no-repeat");
    whole.then(|| Thumbnail {
        url: url.into(),
        crop: Some(crop),
    })
}

/// The address of the file an image page shows. None if it shows none.
fn parse_image_page(html: &str, page_url: &str) -> Option<Url> {
    let document = Html::parse_document(html);
    let source = select(&document, "img#img")?.attr("src")?.to_string();
    Url::parse(page_url).ok()?.join(&source).ok()
}

/// Whether an image is on one of the site's own servers.
fn is_safe_image(url: &Url, site: &Site) -> bool {
    let safe = url.scheme() == "https" && url.username().is_empty() && url.password().is_none();
    let host = url.host_str().unwrap_or_default();
    let ours = url.port().is_none() && (host == site.host || Some(host) == site.asset_host);
    safe && (host.ends_with(".hath.network") || ours)
}

fn crop(file: &PathBuf, crop: Crop) -> Result<Vec<u8>> {
    let broken =
        |error: &dyn std::fmt::Display| Error::invalid_response(format!("a sheet of thumbnails is broken: {error}"));
    let bytes = std::fs::read(file).map_err(|error| broken(&error))?;
    let sheet = image::load_from_memory(&bytes).map_err(|error| broken(&error))?;
    let fits = |start: u32, length: u32, whole: u32| start.checked_add(length).is_some_and(|end| end <= whole);
    if !fits(crop.x, crop.width, sheet.width()) || !fits(crop.y, crop.height, sheet.height()) {
        return Err(broken(&"it is too small"));
    }
    let mut png = std::io::Cursor::new(Vec::new());
    let part = sheet.crop_imm(crop.x, crop.y, crop.width, crop.height);
    part.write_to(&mut png, image::ImageFormat::Png)
        .map_err(|error| broken(&error))?;
    Ok(png.into_inner())
}

struct Open {
    connection: Connection,
    reference: Reference,
    count: usize,
    index_page_size: usize,
    /// The image pages found so far, by number.
    pages: RefCell<BTreeMap<usize, ImagePage>>,
    limit_reached: Rc<Cell<bool>>,
}

/// An open gallery.
#[derive(Clone)]
struct Gallery(Rc<Open>);

impl Gallery {
    /// Names work on its way, which is this sign-in's if the site needs one.
    fn key(&self, what: &str, number: usize) -> String {
        let Reference { gallery, token, .. } = &self.0.reference;
        let Connection { site, access } = &self.0.connection;
        let session = access.as_ref().map(Access::name).unwrap_or_default();
        format!("{}:{session}:{gallery}:{token}:{what}:{number}", site.id)
    }

    /// Names a file in the cache, which is this account's if the site needs
    /// one. Signing in again doesn't load it again.
    fn file_key(&self, file: &str) -> String {
        let Connection { site, access } = &self.0.connection;
        format!("{}:{}:{file}", site.id, access.as_ref().map_or("", Access::account_name))
    }

    async fn page(&self, number: usize, io: &Io) -> Result<ImagePage> {
        self.0.connection.check()?;
        if let Some(page) = self.0.pages.borrow().get(&number) {
            return Ok(page.clone());
        }
        let index = (number - 1) / self.0.index_page_size;
        let gallery = self.clone();
        let load = move |io: Io| async move {
            let (connection, reference) = (gallery.0.connection.clone(), gallery.0.reference.clone());
            let query = if index == 0 {
                String::new()
            } else {
                format!("?p={index}")
            };
            let request = Request::get(format!("{}{query}", reference.page_url), "text/html");
            let options = Options {
                policy: PAGES_POLICY,
                request: connection.sign(request),
                timeout: source::API_TIMEOUT,
                guard: connection.guard(),
            };
            let handle = move |response: Response| async move { read_index(&connection, &reference, response).await };
            let pages = Rc::new(io.request(options, handle).await?);
            gallery.remember(&pages);
            Ok(pages)
        };
        let pages = io.share(&self.key("index", index), load).await?;
        // The same gallery, opened another time, may have sent the request.
        self.remember(&pages);
        let page = self.0.pages.borrow().get(&number).cloned();
        page.ok_or_else(|| Error::invalid_response(format!("the index page has no image {number}")))
    }

    fn remember(&self, pages: &BTreeMap<usize, ImagePage>) {
        let pages = pages.iter().map(|(number, page)| (*number, page.clone()));
        self.0.pages.borrow_mut().extend(pages);
    }

    /// Refuses requests for images once the site has said it is enough.
    fn limit(&self) -> Guard {
        let (limit_reached, connection) = (self.0.limit_reached.clone(), self.0.connection.clone());
        Rc::new(move || match limit_reached.get() {
            true => Err(Error::new(ErrorKind::RateLimited, "the image viewing limit is reached")),
            false => connection.check(),
        })
    }

    /// The site answers 509 when the user has viewed all it allows.
    fn check_limit(&self) -> impl Fn(&Response) -> Result<()> {
        let (limit, limit_reached) = (self.limit(), self.0.limit_reached.clone());
        move |response| {
            if response.status == 509 {
                limit_reached.set(true);
            }
            limit()
        }
    }

    async fn media(self, number: usize, io: Io) -> Result<CachedFile> {
        let page = self.page(number, &io).await?;
        let key = self.file_key(&format!("image:{}:{}:{number}", self.0.reference.gallery, page.token));
        let load = || async {
            self.limit()()?;
            let connection = &self.0.connection;
            let options = |policy, request, timeout| Options {
                policy,
                request: connection.sign(request),
                timeout,
                guard: Some(self.limit()),
            };
            let request = Request::get(&page.url, "text/html");
            let (check, page_url, answering) = (self.check_limit(), page.url.clone(), connection.clone());
            let handle = move |response: Response| async move {
                check(&response)?;
                answering.check_page(&response)?;
                let url = parse_image_page(&response.text().await?, &page_url)
                    .ok_or_else(|| answering.empty("the image page has no image"))?;
                match is_safe_image(&url, answering.site) {
                    true => Ok(url),
                    false => Err(Error::invalid_response("the image is on a server that isn't the site's")),
                }
            };
            let url = io
                .request(options(PAGES_POLICY, request, source::API_TIMEOUT), handle)
                .await?;
            let request = Request::get(url.as_str(), "image/*").header("referer", &page.url);
            let (check, answering) = (self.check_limit(), connection.clone());
            let check = move |response: &Response| {
                check(response)?;
                answering.check_response(url.as_str(), response)?;
                source::check_media(response, Kind::Image)
            };
            io.download(&key, options(IMAGES_POLICY, request, source::FILE_TIMEOUT), check)
                .await
        };
        io.cached(&key, load).await
    }

    async fn thumbnail(self, number: usize, io: Io) -> Result<CachedFile> {
        let page = self.page(number, &io).await?;
        let thumbnail = page
            .thumbnail
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "the page has no thumbnail"))?;
        let key = self.file_key(&format!("thumbnail:{}", thumbnail.url));
        let connection = self.0.connection.clone();
        let file_key = key.clone();
        let load = move |io: Io| async move {
            let request = Request::get(&thumbnail.url, "image/*");
            let options = Options {
                policy: THUMBNAILS_POLICY,
                request: connection.sign(request),
                timeout: source::API_TIMEOUT,
                guard: connection.guard(),
            };
            let check = move |response: &Response| {
                connection.check_response(&thumbnail.url, response)?;
                source::check_media(response, Kind::Image)
            };
            io.cached(&file_key, || io.download(&file_key, options, check)).await
        };
        let session = self.0.connection.access.as_ref().map(Access::name).unwrap_or_default();
        let file: CachedFile = io.share(&format!("{key}:file:{session}"), load).await?;
        let Some(part) = thumbnail.crop else {
            return Ok(file);
        };
        let Crop { x, y, width, height } = part;
        let key = format!("{key}:{x},{y},{width}x{height}");
        let cut = || async {
            let png = tokio::task::spawn_blocking(move || crop(&file.path, part)).await;
            io.store(
                &key,
                "image/png",
                &png.map_err(|_| Error::invalid_response("a sheet of thumbnails is broken"))??,
            )
        };
        io.cached(&key, cut).await
    }
}

impl Source for Gallery {
    fn count(&self) -> usize {
        self.0.count
    }

    fn media_key(&self, index: usize) -> String {
        self.key("media", index + 1)
    }

    fn load_media(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        Box::pin(self.clone().media(index + 1, io))
    }

    fn thumbnail_key(&self, index: usize) -> Option<String> {
        Some(self.key("thumbnail", index + 1))
    }

    fn load_thumbnail(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        Box::pin(self.clone().thumbnail(index + 1, io))
    }

    fn load_link(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<String>> {
        let gallery = self.clone();
        Box::pin(async move { Ok(gallery.page(index + 1, &io).await?.url) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::{self, Answer, FakeWeb};

    fn reference() -> Reference {
        parse_url(&E_HENTAI, "https://e-hentai.org/g/42/0123456789/").unwrap()
    }

    fn image_urls(gallery: u64, pages: impl IntoIterator<Item = usize>) -> Vec<String> {
        pages
            .into_iter()
            .map(|page| format!("https://images.hath.network/{gallery}/{page}.png"))
            .collect()
    }

    #[test]
    fn only_gallery_addresses_are_taken() {
        let taken = parse_url(&E_HENTAI, "https://e-hentai.org/g/42/ABCDEF1234").unwrap();
        assert_eq!(taken.page_url, "https://e-hentai.org/g/42/abcdef1234/");
        for rejected in [
            "http://e-hentai.org/g/42/abcdef1234/",
            "https://exhentai.org/g/42/abcdef1234/",
            "https://e-hentai.org.evil.test/g/42/abcdef1234/",
            "https://e-hentai.org:8443/g/42/abcdef1234/",
            "https://e-hentai.org/g/42/abcdef1234/?p=1",
            "https://e-hentai.org/g/42/abcdef123/",
            "https://e-hentai.org/s/abcdef1234/42-1",
        ] {
            assert_eq!(parse_url(&E_HENTAI, rejected), None, "{rejected}");
        }
    }

    #[test]
    fn only_the_grid_of_an_index_page_counts() {
        let html = r##"
            <a href="/s/abcdef/42-80">description</a>
            <div id="gdt">
              <a href="/s/ABCDEF/42-1/"><div style="background:url(https://ehgt.org/t/1.jpg)"></div></a>
              <a href="https://exhentai.org/s/abcdef/42-2">another site</a>
              <a href="https://e-hentai.org.evil.test/s/abcdef/42-3">lookalike</a>
              <a href="/s/abcdef/43-4">another gallery</a>
              <a href="/s/abcdef/42-5"><div style="background:url(https://evil.test/5.jpg)"></div></a>
            </div>
            <div class="comment"><a href="/s/ffffff/42-1">another page 1</a></div>"##;
        let pages = parse_index(html, &reference());
        assert_eq!(pages.keys().copied().collect::<Vec<_>>(), [1, 5]);
        assert_eq!(
            (pages[&1].url.as_str(), pages[&1].token.as_str()),
            ("https://e-hentai.org/s/ABCDEF/42-1", "abcdef")
        );
        assert_eq!(
            pages[&1].thumbnail,
            Some(Thumbnail {
                url: "https://ehgt.org/t/1.jpg".into(),
                crop: None
            })
        );
        assert_eq!(pages[&5].thumbnail, None);
    }

    #[test]
    fn a_thumbnail_can_be_a_part_of_a_file() {
        let thumbnail = |style: &str| {
            let html = format!(r#"<div id="gdt"><a href="/s/abcdef/42-1"><div style="{style}"></div></a></div>"#);
            parse_index(&html, &reference())[&1].thumbnail.clone()
        };
        let sheet = "https://a.hath.network/cm/1.webp";
        let found = thumbnail(&format!(
            "width:200px;height:281px;background:transparent url({sheet}) -400px 0 no-repeat"
        ));
        assert_eq!(
            found,
            Some(Thumbnail {
                url: sheet.into(),
                crop: Some(Crop {
                    x: 400,
                    y: 0,
                    width: 200,
                    height: 281
                })
            })
        );
        for broken in [
            format!("width:200px;background:url({sheet}) -400px 0 no-repeat"),
            format!("width:200px;height:281px;background:url({sheet}) 400px 0 no-repeat"),
            format!("width:200px;height:281px;background:url({sheet})"),
        ] {
            assert_eq!(thumbnail(&broken), None, "{broken}");
        }
    }

    #[test]
    fn images_come_only_from_the_sites_own_servers() {
        let found = |source: &str| {
            let html = format!(r#"<img src="x"><img id="img" src="{source}">"#);
            let url = parse_image_page(&html, "https://e-hentai.org/s/abcdef/42-1").unwrap();
            is_safe_image(&url, &E_HENTAI).then(|| String::from(url))
        };
        let accepted = "https://a.hath.network:4433/h/1/keystamp=2;fileindex=3/1.jpg";
        assert_eq!(found(accepted).as_deref(), Some(accepted));
        assert_eq!(found("/ehg/1.jpg").as_deref(), Some("https://e-hentai.org/ehg/1.jpg"));
        for rejected in [
            "http://a.hath.network/1.jpg",
            "https://evil.test/1.jpg",
            "https://user@a.hath.network/1.jpg",
            "https://s.exhentai.org/1.jpg",
        ] {
            assert_eq!(found(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn images_arrive_in_order_and_share_their_index_pages() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_e_hentai_gallery(501, 45);
            let web = fake.web("e-hentai-window");
            let loaded = web.load(&location, false).await.unwrap();
            assert_eq!((loaded.items.len(), loaded.items[0].name.as_str()), (45, "Page 001"));
            loaded.viewing.select(Some(10));
            // Long enough for all of them.
            tokio::time::sleep(std::time::Duration::from_secs(120)).await;
            let order = (11..=16).chain((6..=10).rev()).chain(17..=31);
            assert_eq!(fake.urls("images.hath.network"), image_urls(501, order));
            let index = |url: &String| url.starts_with(&location);
            let indexes: Vec<_> = fake.urls("e-hentai.org").into_iter().filter(index).collect();
            assert_eq!(indexes, [location.clone(), format!("{location}?p=1")]);
            assert_eq!(
                loaded.viewing.link(30).await.unwrap(),
                "https://e-hentai.org/s/abcdef/501-31"
            );
            assert_eq!(
                web.load("https://e-hentai.org/g/9/abcdef1234/", false)
                    .await
                    .err()
                    .unwrap()
                    .kind,
                ErrorKind::NotFound
            );
        });
    }

    #[test]
    fn a_gallery_opened_again_shares_an_index_page_on_its_way() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_e_hentai_gallery(502, 5);
            fake.hold(&location);
            let web = fake.web("e-hentai-again");
            let first = web.load(&location, false).await.unwrap().viewing;
            first.select(Some(0));
            let second = web.load(&location, true).await.unwrap().viewing;
            second.select(Some(0));
            first.end();
            fake.let_go(&location);
            second.media(1, Priority::High).result().await.unwrap();
            let sent = fake.urls("e-hentai.org");
            assert_eq!(sent.iter().filter(|url| **url == location).count(), 1);
        });
    }

    #[test]
    fn the_viewing_limit_stops_images_and_nothing_else() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_e_hentai_gallery(503, 5);
            fake.route("https://images.hath.network/503/1.png", 509, "", "");
            let web = fake.web("e-hentai-limit");
            let viewing = web.load(&location, false).await.unwrap().viewing;
            assert_eq!(
                viewing.media(0, Priority::High).result().await.unwrap_err().kind,
                ErrorKind::RateLimited
            );
            let before = fake.requests().len();
            assert_eq!(
                viewing.media(1, Priority::High).result().await.unwrap_err().kind,
                ErrorKind::RateLimited
            );
            assert_eq!(fake.requests().len(), before);
            viewing.thumbnail(1, Priority::Normal).unwrap().result().await.unwrap();
        });
    }

    #[test]
    fn a_part_of_a_sheet_becomes_a_thumbnail_of_its_own() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_e_hentai_gallery(504, 3);
            let sheet = image::RgbImage::from_fn(30, 8, |x, _| image::Rgb([(x / 10) as u8, 0, 0]));
            let mut webp = std::io::Cursor::new(Vec::new());
            sheet.write_to(&mut webp, image::ImageFormat::WebP).unwrap();
            let answer = Answer::new(200, "image/webp", webp.into_inner());
            fake.answer("https://a.hath.network/sheet.webp", move |_| answer.clone());
            let link = |page: usize| {
                let style = format!(
                    "width:10px;height:8px;background:url(https://a.hath.network/sheet.webp) -{}px 0 no-repeat",
                    page * 10 - 10
                );
                format!(r#"<a href="/s/abcdef/504-{page}"><div style="{style}"></div></a>"#)
            };
            // The last one is not in the sheet.
            let links: String = [1, 2, 4].into_iter().map(link).collect();
            fake.route(
                &location,
                200,
                "text/html",
                &format!(r#"<div id="gdt">{}</div>"#, links.replace("504-4", "504-3")),
            );
            let web = fake.web("e-hentai-sheet");
            let viewing = web.load(&location, false).await.unwrap().viewing;
            let second = viewing.thumbnail(1, Priority::Normal).unwrap().result().await.unwrap();
            let part = image::load_from_memory(&std::fs::read(second.path).unwrap())
                .unwrap()
                .into_rgb8();
            assert_eq!((part.dimensions(), part.get_pixel(0, 0).0), ((10, 8), [1, 0, 0]));
            viewing.thumbnail(0, Priority::Normal).unwrap().result().await.unwrap();
            assert!(viewing.thumbnail(2, Priority::Normal).unwrap().result().await.is_err());
            assert_eq!(fake.urls("a.hath.network").len(), 1);
        });
    }

    #[test]
    fn ex_hentai_needs_an_account_and_says_how_long_its_index_pages_are() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_ex_hentai_gallery(601, 90);
            let account = Arc::new(Account::default());
            let web = fake.web_for("exhentai", account.clone());
            let kind = |result: Result<Loaded>| result.err().map(|error| error.kind);
            assert_eq!(kind(web.load(&location, false).await), Some(ErrorKind::SignInRequired));
            assert_eq!(fake.requests().len(), 0);
            account.sign_in("43", "abcdef").unwrap();
            assert_eq!(kind(web.load(&location, false).await), Some(ErrorKind::SignInRequired));
            assert_eq!(fake.requests().len(), 1);

            account.sign_in("42", "abcdef").unwrap();
            let loaded = web.load(&location, false).await.unwrap();
            assert_eq!(loaded.origin, "ExHentai · 90 pages");
            loaded.viewing.thumbnail(39, Priority::Normal).unwrap().result().await.unwrap();
            loaded.viewing.media(89, Priority::High).result().await.unwrap();
            let index = |url: &String| url.starts_with(&location);
            let indexes: Vec<_> = fake.urls("exhentai.org").into_iter().filter(index).collect();
            assert_eq!(indexes[2..], [format!("{location}?p=2")]);
            assert_eq!(fake.urls("images.hath.network"), image_urls(601, [90]));
        });
    }

    #[test]
    fn only_the_sites_own_pages_renew_the_accounts_cookie() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_ex_hentai_gallery(603, 2);
            fake.answer("https://images.hath.network/603/1.png", |_| {
                let mut answer = Answer::new(200, "image/png", "image");
                answer.headers.push(("set-cookie".into(), "igneous=other; path=/".into()));
                answer
            });
            let account = Arc::new(Account::default());
            account.sign_in("42", "abcdef").unwrap();
            let web = fake.web_for("exhentai-cookie", account.clone());
            let viewing = web.load(&location, false).await.unwrap().viewing;
            for index in 0..2 {
                viewing.media(index, Priority::High).result().await.unwrap();
            }
            let requests = fake.requests();
            let page = requests.iter().find(|request| request.url.ends_with("/603-2")).unwrap();
            let cookie = page.headers.iter().find(|header| header.0 == "cookie").unwrap();
            assert!(cookie.1.ends_with("; igneous=0123ab"), "{}", cookie.1);
        });
    }

    #[test]
    fn only_ex_hentais_own_servers_can_refuse_the_account() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_ex_hentai_gallery(604, 4);
            fake.route("https://images.hath.network/604/1.png", 403, "", "");
            fake.route("https://images.hath.network/604/2.png", 302, "", "");
            fake.route("https://exhentai.org/s/abcdef/604-3", 302, "", "");
            fake.route("https://s.exhentai.org/t/604/4.jpg", 403, "", "");
            let account = Arc::new(Account::default());
            account.sign_in("42", "abcdef").unwrap();
            let web = fake.web_for("exhentai-refusal", account);
            let viewing = web.load(&location, false).await.unwrap().viewing;
            for (index, kind) in [ErrorKind::Unavailable, ErrorKind::Unavailable, ErrorKind::SignInRequired]
                .into_iter()
                .enumerate()
            {
                let refused = viewing.media(index, Priority::High).result().await.unwrap_err();
                assert_eq!(refused.kind, kind, "image {}", index + 1);
            }
            let thumbnail = viewing.thumbnail(3, Priority::Normal).unwrap().result().await;
            assert_eq!(thumbnail.unwrap_err().kind, ErrorKind::SignInRequired);
        });
    }

    #[test]
    fn a_gallery_ends_with_the_sign_in_it_was_opened_with() {
        fake::run(async {
            let fake = FakeWeb::new();
            let location = fake.add_ex_hentai_gallery(602, 3);
            let account = Arc::new(Account::default());
            account.sign_in("42", "abcdef").unwrap();
            let web = fake.web_for("exhentai-session", account.clone());
            let viewing = web.load(&location, false).await.unwrap().viewing;
            viewing.media(0, Priority::High).result().await.unwrap();
            // One that is under way when the user signs out ends too.
            fake.hold("https://exhentai.org/s/abcdef/602-2");
            let second = viewing.media(1, Priority::High);
            fake::settle().await;
            account.sign_out();
            fake.let_go("https://exhentai.org/s/abcdef/602-2");
            assert_eq!(second.result().await.unwrap_err().kind, ErrorKind::SignInRequired);
            let before = fake.requests().len();
            for index in 0..3 {
                let refused = viewing.media(index, Priority::High).result().await.unwrap_err();
                assert_eq!(refused.kind, ErrorKind::SignInRequired);
            }
            assert_eq!(fake.requests().len(), before);
            // What the same account loaded before is still there.
            account.sign_in("42", "abcdef").unwrap();
            let viewing = web.load(&location, false).await.unwrap().viewing;
            viewing.media(0, Priority::High).result().await.unwrap();
            assert_eq!(fake.urls("images.hath.network"), image_urls(602, [1]));
        });
    }
}
