//! nhentai galleries, through the public v2 API. One request gives every
//! page, and another where the files are. `docs/nhentai-provider.md` has the
//! site's rules: 20 galleries a minute, and never a file address that was
//! guessed.

use super::acquire::{Acquisitions, Io};
use super::broker::{Broker, Options, Policy};
use super::cache::CachedFile;
use super::source::{self, Item, Loaded, Provider, Source};
use super::transport::{Request, Response};
use super::viewing::Viewing;
use super::{Error, ErrorKind, Result};
use crate::sniff::Kind;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Duration;
use tokio::time::Instant;
use url::Url;

const HOST: &str = "nhentai.net";
const SERVERS_URL: &str = "https://nhentai.net/api/v2/cdn";
const SERVERS_LIFETIME: Duration = Duration::from_secs(60 * 60);
const API_POLICY: Policy = source::policy("nhentai:api", 3000);
const IMAGES_POLICY: Policy = source::policy("nhentai:images", 1000);
const THUMBNAILS_POLICY: Policy = source::policy("nhentai:thumbnails", 200);

/// The site asks for a name and version here.
fn user_agent() -> String {
    let version = option_env!("PIXVITTA_VERSION").unwrap_or("0.0.0");
    format!("Pixvitta/{version} (+https://github.com/raulferrodrigues/pixvitta)")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    gallery: u64,
    /// The page the address was for, if it was for one.
    page: Option<u64>,
}

impl Reference {
    fn page_url(&self) -> String {
        format!("https://{HOST}/g/{}/", self.gallery)
    }
}

#[derive(Debug)]
struct Page {
    number: u64,
    name: String,
    path: String,
    thumbnail: Option<String>,
    size: Option<(u32, u32)>,
}

#[derive(Debug)]
struct Gallery {
    title: String,
    pages: Vec<Page>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Servers {
    images: Vec<String>,
    thumbnails: Vec<String>,
}

#[derive(Default)]
struct Known {
    galleries: HashMap<u64, Rc<Gallery>>,
    servers: Option<(Servers, Instant)>,
}

pub struct NHentai {
    broker: Broker,
    acquisitions: Acquisitions,
    known: Rc<RefCell<Known>>,
}

impl NHentai {
    pub fn new(broker: Broker, acquisitions: Acquisitions) -> NHentai {
        NHentai {
            broker,
            acquisitions,
            known: Rc::default(),
        }
    }
}

impl Provider for NHentai {
    fn matches(&self, url: &Url) -> bool {
        url.host_str() == Some(HOST)
    }

    fn load(&self, location: String, refresh: bool) -> LocalBoxFuture<'static, Result<Loaded>> {
        let (broker, acquisitions, known) = (self.broker.clone(), self.acquisitions.clone(), self.known.clone());
        Box::pin(async move {
            let reference = parse_url(&location)
                .ok_or_else(|| Error::new(ErrorKind::InvalidLocation, "not the address of an nhentai gallery"))?;
            let id = reference.gallery;
            let before = known.borrow().galleries.get(&id).filter(|_| !refresh).cloned();
            let gallery = match before {
                Some(gallery) => gallery,
                None => {
                    let url = format!("https://{HOST}/api/v2/galleries/{id}");
                    let gallery = Rc::new(request(&broker, url, move |payload| parse_gallery(id, &payload)).await?);
                    known.borrow_mut().galleries.insert(id, gallery.clone());
                    gallery
                }
            };
            let fresh = |known: &Known| {
                known
                    .servers
                    .clone()
                    .filter(|(_, since)| since.elapsed() < SERVERS_LIFETIME)
            };
            let before = fresh(&known.borrow());
            let servers = match before {
                Some((servers, _)) => servers,
                None => {
                    let servers = request(&broker, SERVERS_URL.to_string(), |payload| parse_servers(&payload)).await?;
                    known.borrow_mut().servers = Some((servers.clone(), Instant::now()));
                    servers
                }
            };
            Ok(loaded(acquisitions, &reference, gallery, servers))
        })
    }
}

async fn request<T: 'static>(
    broker: &Broker,
    url: String,
    parse: impl FnOnce(Value) -> Result<T> + 'static,
) -> Result<T> {
    let request = Request::get(url, "application/json").header("user-agent", user_agent());
    let check = |response: &Response| match response.status {
        404 => Err(Error::new(ErrorKind::NotFound, "there is no such gallery")),
        _ if !response.ok() => Err(Error::unavailable(format!("nhentai returned {}", response.status))),
        _ => Ok(()),
    };
    source::request_json(broker, API_POLICY, request, check, parse).await
}

/// Takes the address of a gallery or of one of its pages.
fn parse_url(location: &str) -> Option<Reference> {
    let url = Url::parse(location.trim()).ok()?;
    if !source::plain_https(&url) || url.host_str() != Some(HOST) {
        return None;
    }
    let path = url.path().strip_prefix("/g/")?;
    let mut parts = path.strip_suffix('/').unwrap_or(path).split('/');
    let number =
        |part: &str, digits: usize| (source::is_number(part) && part.len() <= digits).then(|| part.parse().ok())?;
    let gallery = number(parts.next()?, 10)?;
    let page = match parts.next() {
        Some(part) => Some(number(part, 6)?),
        None => None,
    };
    parts.next().is_none().then_some(Reference { gallery, page })
}

/// The site bans whoever asks for addresses that don't exist, so a path is
/// used exactly as it was given, or not at all.
fn valid_path(value: Option<&Value>, media: &str) -> Option<String> {
    let path = value?.as_str()?;
    let name = path
        .strip_prefix("galleries/")?
        .strip_prefix(media)?
        .strip_prefix('/')?;
    let mut parts = name.split('.');
    let stem = parts.next()?;
    let safe = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    let valid = !stem.is_empty()
        && stem.bytes().all(safe)
        && parts.all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        && source::is_image_name(name);
    valid.then(|| path.to_string())
}

fn parse_gallery(id: u64, payload: &Value) -> Result<Gallery> {
    if payload.get("id").and_then(Value::as_u64) != Some(id) {
        return Err(Error::invalid_response("the answer was for another gallery"));
    }
    let media = payload.get("media_id").and_then(Value::as_str).map(str::trim);
    let media = media.filter(|media| !media.is_empty() && media.bytes().all(|byte| byte.is_ascii_digit()));
    let (Some(media), Some(pages)) = (media, payload.get("pages").and_then(Value::as_array)) else {
        return Err(Error::invalid_response("the gallery is incomplete"));
    };
    let titles = payload.get("title");
    let title = ["english", "pretty", "japanese"].iter().find_map(|language| {
        titles?
            .get(language)?
            .as_str()
            .map(str::trim)
            .filter(|title| !title.is_empty())
    });
    let mut valid = BTreeMap::new();
    for page in pages {
        let number = page.get("number").and_then(Value::as_u64).filter(|number| *number > 0);
        if let (Some(number), Some(path)) = (number, valid_path(page.get("path"), media)) {
            valid.entry(number).or_insert((path, page));
        }
    }
    let digits = valid.keys().last().map_or(3, |last| last.to_string().len().max(3));
    let pages: Vec<_> = valid
        .into_iter()
        .map(|(number, (path, page))| {
            let side = |name: &str| u32::try_from(page.get(name)?.as_u64()?).ok().filter(|side| *side > 0);
            let extension = path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
            Page {
                number,
                name: format!("Page {number:0digits$}.{extension}"),
                thumbnail: valid_path(page.get("thumbnail"), media),
                size: side("width").zip(side("height")),
                path,
            }
        })
        .collect();
    if pages.is_empty() {
        return Err(Error::new(ErrorKind::NoMedia, "the gallery has no images"));
    }
    Ok(Gallery {
        title: title.map_or_else(|| format!("nhentai gallery {id}"), str::to_string),
        pages,
    })
}

fn parse_servers(payload: &Value) -> Result<Servers> {
    let servers = |name: &str| -> Vec<String> {
        let list = payload.get(name).and_then(Value::as_array).into_iter().flatten();
        list.filter_map(|server| {
            let url = Url::parse(server.as_str()?).ok()?;
            let ours = url.host_str()?.ends_with(".nhentai.net");
            let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
            (source::plain_https(&url) && ours && bare).then(|| url.origin().ascii_serialization())
        })
        .collect()
    };
    let servers = Servers {
        images: servers("image_servers"),
        thumbnails: servers("thumb_servers"),
    };
    if servers.images.is_empty() || servers.thumbnails.is_empty() {
        return Err(Error::invalid_response("no servers to get files from"));
    }
    Ok(servers)
}

/// A page always has the same server, and the pages are spread over all of
/// them, as in the site's own reader.
fn file_url(servers: &[String], page: u64, path: &str) -> String {
    format!("{}/{path}", servers[(page as usize - 1) % servers.len()])
}

struct Open {
    page_url: String,
    gallery: Rc<Gallery>,
    servers: Servers,
}

fn loaded(acquisitions: Acquisitions, reference: &Reference, gallery: Rc<Gallery>, servers: Servers) -> Loaded {
    let items = gallery.pages.iter().map(|page| Item {
        key: format!("{}:page:{}", reference.gallery, page.number),
        name: page.name.clone(),
        kind: Kind::Image,
        size: page.size,
    });
    let asked = gallery
        .pages
        .iter()
        .position(|page| Some(page.number) == reference.page);
    Loaded {
        provider: "nhentai",
        location: reference.page_url(),
        title: gallery.title.clone(),
        origin: format!("nhentai · {} pages", gallery.pages.len()),
        // The site asks for galleries not to be put together page by page.
        can_download_all: false,
        items: items.collect(),
        selected: asked.unwrap_or(0),
        viewing: Viewing::new(
            acquisitions,
            Rc::new(Open {
                page_url: reference.page_url(),
                gallery,
                servers,
            }),
        ),
    }
}

impl Open {
    fn download(key: String, url: String, policy: Policy, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        Box::pin(async move {
            let request = Request::get(url, "image/*").header("user-agent", user_agent());
            let options = Options {
                policy,
                request,
                timeout: source::FILE_TIMEOUT,
                guard: None,
            };
            let download = || io.download(&key, options, |response| source::check_media(response, Kind::Image));
            io.cached(&key, download).await
        })
    }
}

impl Source for Open {
    fn count(&self) -> usize {
        self.gallery.pages.len()
    }

    // By path, as the servers may change.
    fn media_key(&self, index: usize) -> String {
        format!("nhentai:{}", self.gallery.pages[index].path)
    }

    fn load_media(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        let page = &self.gallery.pages[index];
        let url = file_url(&self.servers.images, page.number, &page.path);
        Open::download(self.media_key(index), url, IMAGES_POLICY, io)
    }

    fn thumbnail_key(&self, index: usize) -> Option<String> {
        self.gallery.pages[index]
            .thumbnail
            .as_ref()
            .map(|path| format!("nhentai:{path}"))
    }

    fn load_thumbnail(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        let page = &self.gallery.pages[index];
        match (&page.thumbnail, self.thumbnail_key(index)) {
            (Some(path), Some(key)) => Open::download(
                key,
                file_url(&self.servers.thumbnails, page.number, path),
                THUMBNAILS_POLICY,
                io,
            ),
            _ => Box::pin(async { Err(Error::new(ErrorKind::NotFound, "the page has no thumbnail")) }),
        }
    }

    fn load_link(&self, index: usize, _io: Io) -> LocalBoxFuture<'static, Result<String>> {
        let link = format!("{}{}/", self.page_url, self.gallery.pages[index].number);
        Box::pin(async move { Ok(link) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::broker::Priority;
    use crate::web::fake::{self, FakeWeb};
    use serde_json::json;

    fn page(number: u64, extension: &str) -> Value {
        json!({
            "number": number, "path": format!("galleries/9/{number}.{extension}"), "width": 1050, "height": 1500,
            "thumbnail": format!("galleries/9/{number}t.{extension}"),
        })
    }

    fn with(mut page: Value, name: &str, value: Value) -> Value {
        page[name] = value;
        page
    }

    fn gallery(pages: Vec<Value>) -> Value {
        json!({"id": 1, "media_id": "9", "title": {"english": "Full Title", "pretty": "Pretty"}, "pages": pages})
    }

    #[test]
    fn addresses_of_galleries_and_their_pages_are_taken() {
        assert_eq!(
            parse_url(" https://nhentai.net/g/177013 "),
            Some(Reference {
                gallery: 177013,
                page: None
            })
        );
        let reader = parse_url("https://nhentai.net/g/177013/12/?ref=x#top").unwrap();
        assert_eq!(
            (reader.page, reader.page_url().as_str()),
            (Some(12), "https://nhentai.net/g/177013/")
        );
        for rejected in [
            "http://nhentai.net/g/1/",
            "https://nhentai.net.evil.test/g/1/",
            "https://evil.nhentai.net/g/1/",
            "https://nhentai.net:8443/g/1/",
            "https://user@nhentai.net/g/1/",
            "https://nhentai.net/g/0/",
            "https://nhentai.net/g/1/0/",
            "https://nhentai.net/g/1/2/3/",
            "https://nhentai.net/search/?q=1",
            "nhentai.net/g/1/",
        ] {
            assert_eq!(parse_url(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn pages_are_in_order_and_paths_are_kept_or_refused_whole() {
        let parsed = parse_gallery(1, &gallery(vec![page(2, "png"), page(1, "jpg"), page(10, "webp")])).unwrap();
        assert_eq!(parsed.title, "Full Title");
        let names: Vec<_> = parsed.pages.iter().map(|page| page.name.as_str()).collect();
        assert_eq!(names, ["Page 001.jpg", "Page 002.png", "Page 010.webp"]);
        assert_eq!(parsed.pages[0].size, Some((1050, 1500)));

        let odd = gallery(vec![
            with(page(1, "webp"), "thumbnail", json!("galleries/9/1t.webp.webp")),
            with(page(2, "jpg"), "path", json!("galleries/10/2.jpg")),
            with(page(3, "jpg"), "path", json!("/galleries/9/3.jpg")),
            with(page(4, "jpg"), "path", json!("galleries/9/../4.jpg")),
            with(page(5, "jpg"), "path", json!("galleries/9/5.mp4")),
            with(page(6, "jpg"), "thumbnail", json!("galleries/9/../6t.jpg")),
            with(page(7, "jpg"), "number", json!(1)),
            with(page(8, "jpg"), "number", json!("8")),
            Value::Null,
        ]);
        let parsed = parse_gallery(1, &odd).unwrap();
        let found: Vec<_> = parsed
            .pages
            .iter()
            .map(|page| (page.number, page.thumbnail.as_deref()))
            .collect();
        assert_eq!(found, [(1, Some("galleries/9/1t.webp.webp")), (6, None)]);
    }

    #[test]
    fn a_gallery_must_be_the_one_asked_for_and_have_images() {
        let kind = |payload: Value| parse_gallery(1, &payload).unwrap_err().kind;
        assert_eq!(kind(Value::Null), ErrorKind::InvalidResponse);
        assert_eq!(
            kind(with(gallery(vec![page(1, "jpg")]), "id", json!(2))),
            ErrorKind::InvalidResponse
        );
        assert_eq!(
            kind(with(gallery(vec![page(1, "jpg")]), "media_id", json!("../9"))),
            ErrorKind::InvalidResponse
        );
        assert_eq!(kind(gallery(vec![])), ErrorKind::NoMedia);
        let untitled = with(gallery(vec![page(1, "jpg")]), "title", json!({}));
        assert_eq!(parse_gallery(1, &untitled).unwrap().title, "nhentai gallery 1");
    }

    #[test]
    fn files_come_only_from_the_sites_own_servers() {
        let servers = parse_servers(&json!({
            "image_servers": [
                "https://i1.nhentai.net", "https://i2.nhentai.net/", "http://i3.nhentai.net",
                "https://nhentai.net.evil.test", "https://i4.nhentai.net:8443", "https://i5.nhentai.net/path", 42,
            ],
            "thumb_servers": ["https://t1.nhentai.net"],
        }))
        .unwrap();
        assert_eq!(servers.images, ["https://i1.nhentai.net", "https://i2.nhentai.net"]);
        assert_eq!(servers.thumbnails, ["https://t1.nhentai.net"]);
        assert_eq!(
            file_url(&servers.images, 2, "galleries/9/2.jpg"),
            "https://i2.nhentai.net/galleries/9/2.jpg"
        );
        assert_eq!(
            file_url(&servers.images, 3, "galleries/9/3.jpg"),
            "https://i1.nhentai.net/galleries/9/3.jpg"
        );
        let foreign = json!({"image_servers": ["https://evil.test"], "thumb_servers": ["https://t1.nhentai.net"]});
        assert_eq!(parse_servers(&foreign).unwrap_err().kind, ErrorKind::InvalidResponse);
    }

    #[test]
    fn servers_are_asked_for_once_and_a_refresh_asks_for_the_gallery_only() {
        fake::run(async {
            let fake = FakeWeb::new();
            let api = |id: u64| format!("https://nhentai.net/api/v2/galleries/{id}");
            let first = fake.add_nhentai_gallery(1700, 2);
            let second = fake.add_nhentai_gallery(1701, 3);
            let web = fake.web("nhentai");
            web.load(&first, false).await.unwrap();
            web.load(&second, false).await.unwrap();
            web.load(&first, false).await.unwrap();
            let loaded = web.load(&format!("{second}3/"), true).await.unwrap();
            assert_eq!(
                fake.urls(HOST),
                [api(1700), SERVERS_URL.to_string(), api(1701), api(1701)]
            );
            assert_eq!(loaded.selected, 2);
            loaded
                .viewing
                .thumbnail(1, Priority::Normal)
                .unwrap()
                .result()
                .await
                .unwrap();
            assert_eq!(
                fake.urls("t1.nhentai.net"),
                ["https://t1.nhentai.net/galleries/17010/2t.png"]
            );
        });
    }
}
