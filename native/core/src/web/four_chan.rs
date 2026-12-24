//! 4chan threads, through the read-only JSON API. A thread's attachments are
//! its items, in post order. Its rules are one request a second, and no
//! thread more than once in ten seconds, asking only for what has changed.
//! <https://github.com/4chan/4chan-API>

use super::acquire::{Acquisitions, Io};
use super::broker::{is_cancellation, Broker, Options, Policy, Priority};
use super::cache::CachedFile;
use super::source::{self, Item, Loaded, Provider, Source};
use super::transport::{Request, Response};
use super::viewing::Viewing;
use super::{Error, ErrorKind, Result};
use crate::sniff::Kind;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, SystemTime};
use tokio::time::Instant;
use url::Url;

const HOSTS: &[&str] = &["boards.4chan.org", "boards.4channel.org"];
const REFRESH: Duration = Duration::from_secs(10);
const API_POLICY: Policy = source::policy("four-chan:api", 1000);
const MEDIA_POLICY: Policy = source::policy("four-chan:media", 1000);
const THUMBNAIL_POLICY: Policy = source::policy("four-chan:thumbnails", 200);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    board: String,
    thread: String,
    page_url: String,
}

impl Reference {
    fn api_url(&self) -> String {
        format!("https://a.4cdn.org/{}/thread/{}.json", self.board, self.thread)
    }
}

struct Attachment {
    key: String,
    name: String,
    kind: Kind,
    size: Option<(u32, u32)>,
    media_url: String,
    thumbnail_url: String,
}

struct Thread {
    reference: Reference,
    title: String,
    attachments: Vec<Attachment>,
}

struct Known {
    checked: Instant,
    /// What came of the last request, given again until the next may be sent.
    result: Result<Rc<Thread>>,
    /// The thread as it last loaded, and when the site says it changed.
    loaded: Option<(Rc<Thread>, String)>,
}

pub struct FourChan {
    broker: Broker,
    acquisitions: Acquisitions,
    /// The threads asked for so far, by the address of their JSON.
    threads: Rc<RefCell<HashMap<String, Known>>>,
}

impl FourChan {
    pub fn new(broker: Broker, acquisitions: Acquisitions) -> FourChan {
        FourChan {
            broker,
            acquisitions,
            threads: Rc::default(),
        }
    }
}

impl Provider for FourChan {
    fn matches(&self, url: &Url) -> bool {
        url.host_str().is_some_and(|host| HOSTS.contains(&host))
    }

    fn load(&self, location: String, _refresh: bool) -> LocalBoxFuture<'static, Result<Loaded>> {
        let (broker, acquisitions, threads) = (self.broker.clone(), self.acquisitions.clone(), self.threads.clone());
        Box::pin(async move {
            let reference = parse_url(&location)
                .ok_or_else(|| Error::new(ErrorKind::InvalidLocation, "not the address of a 4chan thread"))?;
            // Loads of one thread at the same time share the request, as
            // only a finished one counts for the ten seconds.
            let api_url = reference.api_url();
            let fetching = |_| async move { fetch(&broker, &threads, reference).await };
            let thread = acquisitions.acquire(&api_url, Priority::High, fetching).result().await?;
            Ok(loaded(acquisitions, thread))
        })
    }
}

fn parse_url(location: &str) -> Option<Reference> {
    let url = Url::parse(location).ok()?;
    let host = url.host_str().filter(|host| HOSTS.contains(host))?;
    if !source::plain_https(&url) || url.query().is_some_and(|query| !query.is_empty()) {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
    let (board, route, thread) = (parts.next()?, parts.next()?, parts.next()?);
    let named = board
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    (named && route == "thread" && source::is_number(thread)).then(|| Reference {
        board: board.to_string(),
        thread: thread.to_string(),
        page_url: format!("https://{host}/{board}/thread/{thread}"),
    })
}

async fn fetch(broker: &Broker, threads: &RefCell<HashMap<String, Known>>, reference: Reference) -> Result<Rc<Thread>> {
    let api_url = reference.api_url();
    let mut request = Request::get(&api_url, "application/json");
    let mut before = None;
    if let Some(known) = threads.borrow().get(&api_url) {
        if known.checked.elapsed() < REFRESH {
            return known.result.clone();
        }
        before = known.loaded.clone();
    }
    if let Some((_, last_modified)) = &before {
        request = request.header("if-modified-since", last_modified);
    }
    let earlier = before.clone();
    let options = Options {
        policy: API_POLICY,
        request,
        timeout: source::API_TIMEOUT,
        guard: None,
    };
    let handle = move |response: Response| async move {
        if let (304, Some(before)) = (response.status, before) {
            return Ok(before);
        }
        match response.status {
            404 | 410 => return Err(Error::new(ErrorKind::NotFound, "there is no such thread")),
            503 => return Err(Error::new(ErrorKind::RateLimited, "4chan asked for fewer requests")),
            _ if !response.ok() => return Err(Error::unavailable(format!("4chan returned {}", response.status))),
            _ => {}
        }
        let last_modified = response.header("last-modified").map(str::to_string);
        let last_modified = last_modified.unwrap_or_else(|| httpdate::fmt_http_date(SystemTime::now()));
        let payload = serde_json::from_slice(&response.bytes().await?);
        let payload = payload.map_err(|_| Error::invalid_response("the thread was not JSON"))?;
        Ok((Rc::new(parse_thread(reference, &payload)?), last_modified))
    };
    let answer = broker.request(options, Priority::High, || true, handle).1.await;
    // Given up or refused, it may never have been sent. Any other failure
    // may have reached the site, and counts like an answer.
    if answer.as_ref().is_err_and(is_cancellation) {
        return answer.map(|(thread, _)| thread);
    }
    let result = answer.as_ref().map(|(thread, _)| thread.clone()).map_err(Error::clone);
    let known = Known {
        checked: Instant::now(),
        result: result.clone(),
        loaded: answer.ok().or(earlier),
    };
    threads.borrow_mut().insert(api_url, known);
    result
}

fn parse_thread(reference: Reference, payload: &Value) -> Result<Thread> {
    let posts = payload.get("posts").and_then(Value::as_array);
    let posts = posts.ok_or_else(|| Error::invalid_response("the thread has no posts"))?;
    let attachments: Vec<_> = posts
        .iter()
        .filter_map(|post| parse_attachment(&reference.board, post))
        .collect();
    if attachments.is_empty() {
        return Err(Error::new(ErrorKind::NoMedia, "the thread has no images or videos"));
    }
    let subject = posts
        .first()
        .and_then(|post| post.get("sub")?.as_str())
        .and_then(source::text_of_html);
    let title = subject.unwrap_or_else(|| format!("/{}/ · Thread {}", reference.board, reference.thread));
    Ok(Thread {
        reference,
        title,
        attachments,
    })
}

fn parse_attachment(board: &str, post: &Value) -> Option<Attachment> {
    let positive = |name: &str| post.get(name)?.as_u64().filter(|number| *number > 0);
    if post.get("filedeleted").and_then(Value::as_u64) == Some(1) {
        return None;
    }
    let (number, stamp) = (positive("no")?, positive("tim")?);
    let extension = post.get("ext")?.as_str()?.to_ascii_lowercase();
    let kind = match extension.as_str() {
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" => Kind::Image,
        ".webm" | ".mp4" => Kind::Video,
        _ => return None,
    };
    let name = post
        .get("filename")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let side = |name: &str| positive(name).and_then(|side| u32::try_from(side).ok());
    let file = format!("https://i.4cdn.org/{board}/{stamp}");
    Some(Attachment {
        key: format!("{number}-{stamp}"),
        name: format!("{}{extension}", name.map_or_else(|| stamp.to_string(), str::to_string)),
        kind,
        size: side("w").zip(side("h")),
        media_url: format!("{file}{extension}"),
        thumbnail_url: format!("{file}s.jpg"),
    })
}

fn loaded(acquisitions: Acquisitions, thread: Rc<Thread>) -> Loaded {
    let items = thread.attachments.iter().map(|attachment| Item {
        key: attachment.key.clone(),
        name: attachment.name.clone(),
        kind: attachment.kind,
        size: attachment.size,
    });
    Loaded {
        provider: "4chan",
        location: thread.reference.page_url.clone(),
        title: thread.title.clone(),
        origin: format!("/{}/ · 4chan", thread.reference.board),
        can_download_all: true,
        items: items.collect(),
        selected: 0,
        viewing: Viewing::new(acquisitions, thread),
    }
}

impl Thread {
    fn download(&self, url: &str, kind: Kind, policy: Policy, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        let accept = if kind == Kind::Image { "image/*" } else { "video/*" };
        let request = Request::get(url, accept).header("referer", &self.reference.page_url);
        let url = url.to_string();
        Box::pin(async move {
            let options = Options {
                policy,
                request,
                timeout: source::FILE_TIMEOUT,
                guard: None,
            };
            let download = || io.download(&url, options, move |response| source::check_media(response, kind));
            io.cached(&url, download).await
        })
    }
}

impl Source for Thread {
    fn count(&self) -> usize {
        self.attachments.len()
    }

    fn media_key(&self, index: usize) -> String {
        self.attachments[index].media_url.clone()
    }

    fn load_media(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        let attachment = &self.attachments[index];
        self.download(&attachment.media_url, attachment.kind, MEDIA_POLICY, io)
    }

    fn thumbnail_key(&self, index: usize) -> Option<String> {
        Some(self.attachments[index].thumbnail_url.clone())
    }

    fn load_thumbnail(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
        self.download(
            &self.attachments[index].thumbnail_url,
            Kind::Image,
            THUMBNAIL_POLICY,
            io,
        )
    }

    fn load_link(&self, index: usize, _io: Io) -> LocalBoxFuture<'static, Result<String>> {
        let link = self.attachments[index].media_url.clone();
        Box::pin(async move { Ok(link) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::{self, FakeWeb};
    use serde_json::json;

    fn thread_at(location: &str) -> Option<String> {
        parse_url(location).map(|reference| reference.page_url)
    }

    #[test]
    fn only_thread_addresses_are_taken() {
        assert_eq!(
            thread_at("https://boards.4channel.org/g/thread/123/a-slug#p456").as_deref(),
            Some("https://boards.4channel.org/g/thread/123")
        );
        for rejected in [
            "http://boards.4chan.org/g/thread/123",
            "https://boards.4chan.org.evil.test/g/thread/123",
            "https://boards.4chan.org:8443/g/thread/123",
            "https://user@boards.4chan.org/g/thread/123",
            "https://boards.4chan.org/g/thread/123?x=1",
            "https://boards.4chan.org/g/thread/0123",
            "https://boards.4chan.org/g/catalog",
        ] {
            assert_eq!(thread_at(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn posts_without_a_file_that_can_be_shown_are_left_out() {
        let reference = parse_url("https://boards.4chan.org/g/thread/1").unwrap();
        let post = |number: u64, extension: &str| json!({"no": number, "tim": 1000 + number, "ext": extension, "filename": "a b"});
        let mut deleted = post(3, ".png");
        deleted["filedeleted"] = json!(1);
        let mut sized = post(4, ".WEBM");
        (sized["w"], sized["h"], sized["filename"]) = (json!(640), json!(480), json!(" "));
        let posts = json!({"posts": [{"no": 1, "sub": "Tea &amp; <b>cake</b>"}, post(2, ".pdf"), deleted, sized, post(5, ".jpg")]});
        let thread = parse_thread(reference.clone(), &posts).unwrap();
        assert_eq!(thread.title, "Tea & cake");
        let found: Vec<_> = thread
            .attachments
            .iter()
            .map(|item| (item.name.as_str(), item.kind, item.size))
            .collect();
        assert_eq!(
            found,
            [
                ("1004.webm", Kind::Video, Some((640, 480))),
                ("a b.jpg", Kind::Image, None)
            ]
        );
        assert_eq!(thread.attachments[0].media_url, "https://i.4cdn.org/g/1004.webm");
        assert_eq!(thread.attachments[0].thumbnail_url, "https://i.4cdn.org/g/1004s.jpg");

        let empty = parse_thread(reference.clone(), &json!({"posts": [{"no": 1}]}))
            .err()
            .unwrap();
        assert_eq!(empty.kind, ErrorKind::NoMedia);
        assert_eq!(
            parse_thread(reference, &json!([])).err().unwrap().kind,
            ErrorKind::InvalidResponse
        );
    }

    #[test]
    fn a_thread_opens_and_its_files_arrive_in_order() {
        fake::run(async {
            let fake = FakeWeb::new();
            let (page, media) = fake.add_thread(1100, 4);
            let web = fake.web("thread");
            let loaded = web.load(&page, false).await.unwrap();
            assert_eq!((loaded.title.as_str(), loaded.items.len()), ("Sample thread", 4));
            loaded.viewing.select(Some(0));
            let file = loaded.viewing.media(0, Priority::Normal).result().await.unwrap();
            assert_eq!(
                std::fs::read(file.path).unwrap(),
                format!("body of {}", media[0]).into_bytes()
            );
            loaded.viewing.media(3, Priority::Low).result().await.unwrap();
            assert_eq!(fake.urls("i.4cdn.org"), media);
            // Every one of them is here now.
            loaded.viewing.select(Some(2));
            loaded.viewing.media(1, Priority::Low).result().await.unwrap();
            assert_eq!(fake.urls("i.4cdn.org").len(), 4);
        });
    }

    #[test]
    fn a_refresh_waits_ten_seconds_and_then_asks_for_changes_only() {
        fake::run(async {
            let fake = FakeWeb::new();
            let (page, _) = fake.add_thread(1200, 2);
            let web = fake.web("refresh");
            let first = web.load(&page, false).await.unwrap();
            web.load(&page, true).await.unwrap();
            assert_eq!(fake.urls("a.4cdn.org").len(), 1);
            tokio::time::advance(Duration::from_secs(11)).await;
            let again = web.load(&page, true).await.unwrap();
            let last = fake.requests().pop().unwrap();
            assert!(last.headers.iter().any(|header| header.0 == "if-modified-since"));
            let keys = |loaded: &Loaded| loaded.items.iter().map(|item| item.key.clone()).collect::<Vec<_>>();
            assert_eq!(keys(&first), keys(&again));
        });
    }

    #[test]
    fn a_thread_that_failed_is_not_asked_for_again_within_ten_seconds() {
        fake::run(async {
            let fake = FakeWeb::new();
            let web = fake.web("failed");
            let empty = r#"{"posts": [{"no": 1}]}"#;
            for (thread, status, body, kind) in [
                (1, 404, "", ErrorKind::NotFound),
                (2, 500, "", ErrorKind::Unavailable),
                (3, 200, empty, ErrorKind::NoMedia),
                // Kept on the wire until it takes too long.
                (4, 200, empty, ErrorKind::Unavailable),
            ] {
                let page = format!("https://boards.4chan.org/g/thread/{thread}");
                let api_url = format!("https://a.4cdn.org/g/thread/{thread}.json");
                fake.route(&api_url, status, "application/json", body);
                if thread == 4 {
                    fake.hold(&api_url);
                }
                let asked = || fake.urls("a.4cdn.org").iter().filter(|url| **url == api_url).count();
                for (seconds, refresh, requests) in [(0, false, 1), (0, false, 1), (9, true, 1), (1, false, 2)] {
                    tokio::time::advance(Duration::from_secs(seconds)).await;
                    assert_eq!(web.load(&page, refresh).await.err().unwrap().kind, kind);
                    assert_eq!(asked(), requests, "{api_url}");
                }
            }
        });
    }

    #[test]
    fn a_failed_refresh_hides_a_thread_for_ten_seconds_only() {
        fake::run(async {
            let fake = FakeWeb::new();
            let (page, _) = fake.add_thread(1250, 2);
            let web = fake.web("failed-refresh");
            web.load(&page, false).await.unwrap();
            tokio::time::advance(Duration::from_secs(10)).await;
            fake.route("https://a.4cdn.org/g/thread/1250.json", 500, "", "");
            for seconds in [0, 9] {
                tokio::time::advance(Duration::from_secs(seconds)).await;
                let error = web.load(&page, true).await.err().unwrap();
                assert_eq!(error.kind, ErrorKind::Unavailable);
                assert_eq!(fake.urls("a.4cdn.org").len(), 2);
            }
            // The site is back, and the thread has not changed since.
            fake.add_thread(1250, 2);
            tokio::time::advance(Duration::from_secs(1)).await;
            assert_eq!(web.load(&page, true).await.unwrap().items.len(), 2);
            let last = fake.requests().pop().unwrap();
            let since = last.headers.iter().find(|header| header.0 == "if-modified-since");
            assert_eq!(since.unwrap().1, "Sun, 01 Nov 2026 12:00:00 GMT");
            assert_eq!(fake.urls("a.4cdn.org").len(), 3);
        });
    }

    #[test]
    fn a_thread_loaded_twice_at_once_is_asked_for_once() {
        fake::run(async {
            let fake = FakeWeb::new();
            let (page, _) = fake.add_thread(1300, 2);
            let web = fake.web("twice");
            let (first, second) = tokio::join!(web.load(&page, false), web.load(&page, true));
            assert_eq!((first.unwrap().items.len(), second.unwrap().items.len()), (2, 2));
            assert_eq!(fake.urls("a.4cdn.org").len(), 1);
        });
    }

    #[test]
    fn errors_say_what_is_wrong() {
        fake::run(async {
            let fake = FakeWeb::new();
            let web = fake.web("errors");
            for (thread, status, kind) in [
                (1, 404, ErrorKind::NotFound),
                (2, 503, ErrorKind::RateLimited),
                (3, 500, ErrorKind::Unavailable),
            ] {
                fake.route(&format!("https://a.4cdn.org/g/thread/{thread}.json"), status, "", "");
                let error = web
                    .load(&format!("https://boards.4chan.org/g/thread/{thread}"), false)
                    .await
                    .err()
                    .unwrap();
                assert_eq!(error.kind, kind);
            }
            for (location, kind) in [
                ("https://boards.4chan.org/g/catalog", ErrorKind::InvalidLocation),
                ("https://example.invalid/", ErrorKind::UnsupportedLocation),
            ] {
                assert_eq!(web.load(location, false).await.err().unwrap().kind, kind);
            }
        });
    }
}
