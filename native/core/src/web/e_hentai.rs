//! E-Hentai galleries. The API gives the title and the number of pages. An
//! image takes up to three requests more: the index page it is on, shared by
//! 20 images, its own page, and the file. `docs/e-hentai-provider.md` has the
//! site's rules.

use super::acquire::{Acquisitions, Io};
use super::broker::{Broker, Guard, Options, Policy};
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
use url::Url;

const ORIGIN: &str = "https://e-hentai.org";
const API_URL: &str = "https://api.e-hentai.org/api.php";
const INDEX_PAGE_SIZE: usize = 20;
/// Far more pages than a gallery can have.
const MAX_PAGES: u64 = 100_000;

const API_POLICY: Policy = source::policy("e-hentai:api", 5000);
const PAGES_POLICY: Policy = source::policy("e-hentai:pages", 1000);
const IMAGES_POLICY: Policy = source::policy("e-hentai:images", 2000);
const THUMBNAILS_POLICY: Policy = source::policy("e-hentai:thumbnails", 200);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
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
    broker: Broker,
    acquisitions: Acquisitions,
    /// Whether the site has said that enough images were viewed. It lasts
    /// until the app restarts, for every gallery.
    limit_reached: Rc<Cell<bool>>,
}

impl EHentai {
    pub fn new(broker: Broker, acquisitions: Acquisitions) -> EHentai {
        EHentai {
            broker,
            acquisitions,
            limit_reached: Rc::default(),
        }
    }
}

impl Provider for EHentai {
    fn matches(&self, url: &Url) -> bool {
        url.host_str() == Some("e-hentai.org")
    }

    fn load(&self, location: String, _refresh: bool) -> LocalBoxFuture<'static, Result<Loaded>> {
        let (broker, acquisitions) = (self.broker.clone(), self.acquisitions.clone());
        let limit_reached = self.limit_reached.clone();
        Box::pin(async move {
            let reference = parse_url(&location)
                .ok_or_else(|| Error::new(ErrorKind::InvalidLocation, "not the address of an E-Hentai gallery"))?;
            let (title, count) = fetch_metadata(&broker, &reference).await?;
            let digits = count.to_string().len().max(3);
            let items = (1..=count).map(|number| Item {
                key: format!("{}:page:{number}", reference.gallery),
                name: format!("Page {number:0digits$}"),
                kind: Kind::Image,
                size: None,
            });
            Ok(Loaded {
                provider: "e-hentai",
                location: reference.page_url.clone(),
                title,
                origin: format!("E-Hentai · {count} pages"),
                can_download_all: true,
                items: items.collect(),
                selected: 0,
                viewing: Viewing::new(
                    acquisitions,
                    Rc::new(Gallery(Rc::new(Open {
                        reference,
                        count,
                        pages: RefCell::default(),
                        limit_reached,
                    }))),
                ),
            })
        })
    }
}

fn parse_url(location: &str) -> Option<Reference> {
    let url = Url::parse(location.trim()).ok()?;
    if !source::plain_https(&url)
        || url.origin().ascii_serialization() != ORIGIN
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
    let page_url = format!("{ORIGIN}/g/{gallery}/{token}/");
    Some(Reference {
        gallery: gallery.parse().ok()?,
        token,
        page_url,
    })
}

/// A gallery's title and number of pages.
async fn fetch_metadata(broker: &Broker, reference: &Reference) -> Result<(String, usize)> {
    let body = json!({"method": "gdata", "gidlist": [[reference.gallery, reference.token]], "namespace": 1});
    let mut request = Request::get(API_URL, "application/json");
    request.json = Some(body.to_string());
    let check = |response: &Response| match response.status {
        503 => Err(Error::new(ErrorKind::RateLimited, "E-Hentai asked for fewer requests")),
        _ => check_response(response),
    };
    let gallery = reference.gallery;
    source::request_json(broker, API_POLICY, request, check, move |payload| {
        parse_metadata(gallery, &payload)
    })
    .await
}

fn parse_metadata(gallery: u64, payload: &Value) -> Result<(String, usize)> {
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
        title.map_or_else(|| format!("E-Hentai gallery {gallery}"), str::to_string),
        count as usize,
    ))
}

fn check_response(response: &Response) -> Result<()> {
    if response.ok() {
        Ok(())
    } else {
        Err(Error::unavailable(format!("E-Hentai returned {}", response.status)))
    }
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
    let ours = source::plain_https(&url) && url.origin().ascii_serialization() == ORIGIN;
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
        thumbnail: parse_thumbnail(link),
    };
    Some((number.parse().ok()?, page))
}

/// The thumbnail is the background of something in the link: a file of its
/// own, or a part of one that several pages share.
fn parse_thumbnail(link: ElementRef) -> Option<Thumbnail> {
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
    if host == "ehgt.org" {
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

/// The address of the file an image page shows, if it is on one of the
/// site's own servers.
fn parse_image_page(html: &str, page_url: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let source = select(&document, "img#img")?.attr("src")?.to_string();
    let url = Url::parse(page_url).ok()?.join(&source).ok()?;
    let safe = url.scheme() == "https" && url.username().is_empty() && url.password().is_none();
    let ours = url.host_str()?.ends_with(".hath.network") || url.origin().ascii_serialization() == ORIGIN;
    (safe && ours).then(|| url.into())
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
    reference: Reference,
    count: usize,
    /// The image pages found so far, by number.
    pages: RefCell<BTreeMap<usize, ImagePage>>,
    limit_reached: Rc<Cell<bool>>,
}

/// An open gallery.
#[derive(Clone)]
struct Gallery(Rc<Open>);

impl Gallery {
    fn key(&self, what: &str, number: usize) -> String {
        format!(
            "e-hentai:{}:{}:{what}:{number}",
            self.0.reference.gallery, self.0.reference.token
        )
    }

    async fn page(&self, number: usize, io: &Io) -> Result<ImagePage> {
        if let Some(page) = self.0.pages.borrow().get(&number) {
            return Ok(page.clone());
        }
        let index = (number - 1) / INDEX_PAGE_SIZE;
        let gallery = self.clone();
        let load = move |io: Io| async move {
            let reference = gallery.0.reference.clone();
            let query = if index == 0 {
                String::new()
            } else {
                format!("?p={index}")
            };
            let request = Request::get(format!("{}{query}", reference.page_url), "text/html");
            let options = Options {
                policy: PAGES_POLICY,
                request,
                timeout: source::API_TIMEOUT,
                guard: None,
            };
            let handle = move |response: Response| async move {
                check_response(&response)?;
                let pages = parse_index(&response.text().await?, &reference);
                if pages.is_empty() {
                    return Err(Error::invalid_response("the index page has no image pages"));
                }
                Ok(pages)
            };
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
        let limit_reached = self.0.limit_reached.clone();
        Rc::new(move || match limit_reached.get() {
            true => Err(Error::new(
                ErrorKind::RateLimited,
                "the image viewing limit of E-Hentai is reached",
            )),
            false => Ok(()),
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
        let key = format!("e-hentai:image:{}:{}:{number}", self.0.reference.gallery, page.token);
        let load = || async {
            self.limit()()?;
            let options = |policy, request, timeout| Options {
                policy,
                request,
                timeout,
                guard: Some(self.limit()),
            };
            let request = Request::get(&page.url, "text/html");
            let (check, page_url) = (self.check_limit(), page.url.clone());
            let handle = move |response: Response| async move {
                check(&response)?;
                check_response(&response)?;
                parse_image_page(&response.text().await?, &page_url)
                    .ok_or_else(|| Error::invalid_response("the image page has no image to trust"))
            };
            let url = io
                .request(options(PAGES_POLICY, request, source::API_TIMEOUT), handle)
                .await?;
            let request = Request::get(url, "image/*").header("referer", &page.url);
            let check = self.check_limit();
            let check = move |response: &Response| {
                check(response)?;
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
        let key = format!("e-hentai:thumbnail:{}", thumbnail.url);
        let file_key = key.clone();
        let load = move |io: Io| async move {
            let request = Request::get(&thumbnail.url, "image/*");
            let options = Options {
                policy: THUMBNAILS_POLICY,
                request,
                timeout: source::API_TIMEOUT,
                guard: None,
            };
            let check = |response: &Response| source::check_media(response, Kind::Image);
            io.cached(&file_key, || io.download(&file_key, options, check)).await
        };
        let file: CachedFile = io.share(&format!("{key}:file"), load).await?;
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
    use crate::web::broker::Priority;
    use crate::web::fake::{self, Answer, FakeWeb};

    fn reference() -> Reference {
        parse_url("https://e-hentai.org/g/42/0123456789/").unwrap()
    }

    fn image_urls(gallery: u64, pages: impl IntoIterator<Item = usize>) -> Vec<String> {
        pages
            .into_iter()
            .map(|page| format!("https://images.hath.network/{gallery}/{page}.png"))
            .collect()
    }

    #[test]
    fn only_gallery_addresses_are_taken() {
        let taken = parse_url("https://e-hentai.org/g/42/ABCDEF1234").unwrap();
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
            assert_eq!(parse_url(rejected), None, "{rejected}");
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
            parse_image_page(
                &format!(r#"<img src="x"><img id="img" src="{source}">"#),
                "https://e-hentai.org/s/abcdef/42-1",
            )
        };
        let accepted = "https://a.hath.network:4433/h/1/keystamp=2;fileindex=3/1.jpg";
        assert_eq!(found(accepted).as_deref(), Some(accepted));
        assert_eq!(found("/ehg/1.jpg").as_deref(), Some("https://e-hentai.org/ehg/1.jpg"));
        for rejected in [
            "http://a.hath.network/1.jpg",
            "https://evil.test/1.jpg",
            "https://user@a.hath.network/1.jpg",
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
}
