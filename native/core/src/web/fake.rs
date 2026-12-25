//! The web as the tests see it: `Transport` answered from memory. An address
//! nobody described gets a 599, so nothing real is ever asked.
//!
//! Tests run on tokio's paused clock: when everything waits, time jumps to
//! the next thing due. Pauses between requests are exact and take no time.

use super::account::Account;
use super::broker::Broker;
use super::cache::Cache;
use super::source::Web;
use super::transport::{Request, Response, Transport};
use super::Result;
use futures_util::future::LocalBoxFuture;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::Instant;
use url::Url;

/// Runs a test the way the app runs the web thread.
pub fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, test);
}

/// Lets everything that can happen now happen.
pub async fn settle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

/// A folder of its own for one test, deleted at the end.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let path = std::env::temp_dir().join(format!("pixvitta-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Default)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Answer {
        Answer {
            status,
            headers: vec![("content-type".into(), content_type.into())],
            body: body.into(),
        }
    }
}

type Route = Rc<dyn Fn(&Request) -> Answer>;

#[derive(Default)]
struct State {
    routes: RefCell<HashMap<String, Route>>,
    held: RefCell<HashMap<String, Rc<Semaphore>>>,
    requests: RefCell<Vec<(Request, Instant)>>,
    dropped: RefCell<Vec<String>>,
    rate_limits: Cell<u32>,
    galleries: RefCell<HashMap<u64, usize>>,
    // Last, so that whatever uses them is gone first.
    scratches: RefCell<Vec<Scratch>>,
}

#[derive(Clone, Default)]
pub struct FakeWeb(Rc<State>);

/// Notes a request that ended before it was answered in full.
struct InFlight {
    web: FakeWeb,
    url: String,
    done: bool,
}

impl InFlight {
    fn finish(&mut self) {
        self.done = true;
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if !self.done {
            self.web.0.dropped.borrow_mut().push(self.url.clone());
        }
    }
}

impl Transport for FakeWeb {
    fn send(&self, request: Request) -> LocalBoxFuture<'static, Result<Response>> {
        let web = self.clone();
        Box::pin(async move {
            let route = web.0.routes.borrow().get(&request.url).cloned();
            let answer = route.map_or_else(|| Answer::new(599, "", ""), |route| route(&request));
            let held = web.0.held.borrow().get(&request.url).cloned();
            let mut flight = InFlight {
                web: web.clone(),
                url: request.url.clone(),
                done: false,
            };
            web.0.requests.borrow_mut().push((request, Instant::now()));
            // The first half of a held body arrives, and the rest once it is
            // let go.
            let (start, end) = answer.body.split_at(answer.body.len() / 2);
            let (start, end) = (start.to_vec(), end.to_vec());
            let first = futures_util::stream::once(async move { Ok(start) });
            let rest = futures_util::stream::once(async move {
                if let Some(held) = held {
                    let _ = held.acquire().await.unwrap();
                }
                flight.finish();
                Ok(end)
            });
            Ok(Response {
                status: answer.status,
                headers: answer.headers,
                body: first.chain(rest).boxed_local(),
            })
        })
    }
}

impl FakeWeb {
    pub fn new() -> FakeWeb {
        FakeWeb::default()
    }

    pub fn answer(&self, url: &str, answer: impl Fn(&Request) -> Answer + 'static) {
        self.0.routes.borrow_mut().insert(url.to_string(), Rc::new(answer));
    }

    /// What an address answers from now on.
    pub fn route(&self, url: &str, status: u16, content_type: &str, body: &str) {
        let answer = Answer::new(status, content_type, body);
        self.answer(url, move |_| answer.clone());
    }

    /// An image whose bytes say where it is from.
    pub fn image(&self, url: &str) {
        self.route(url, 200, "image/png", &format!("body of {url}"));
    }

    /// Keeps the answers from an address on the wire until `let_go`.
    pub fn hold(&self, url: &str) {
        self.0
            .held
            .borrow_mut()
            .insert(url.to_string(), Rc::new(Semaphore::new(0)));
    }

    pub fn let_go(&self, url: &str) {
        self.0
            .held
            .borrow_mut()
            .remove(url)
            .unwrap()
            .add_permits(Semaphore::MAX_PERMITS);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.0
            .requests
            .borrow()
            .iter()
            .map(|request| request.0.clone())
            .collect()
    }

    /// The addresses asked so far on a host, in order.
    pub fn urls(&self, host: &str) -> Vec<String> {
        let on_host = |url: &String| Url::parse(url).unwrap().host_str() == Some(host);
        self.requests()
            .into_iter()
            .map(|request| request.url)
            .filter(on_host)
            .collect()
    }

    /// When each request was sent.
    pub fn times(&self) -> Vec<Instant> {
        self.0.requests.borrow().iter().map(|request| request.1).collect()
    }

    /// The addresses whose requests were ended before their answer was in.
    pub fn dropped(&self) -> Vec<String> {
        self.0.dropped.borrow().clone()
    }

    /// How many times the user would have been told of a rate limit.
    pub fn rate_limits(&self) -> u32 {
        self.0.rate_limits.get()
    }

    pub fn broker(&self) -> Broker {
        let web = Rc::downgrade(&self.0);
        Broker::new(self.clone(), move || {
            if let Some(web) = web.upgrade() {
                web.rate_limits.set(web.rate_limits.get() + 1);
            }
        })
    }

    pub fn cache(&self, name: &str) -> Cache {
        let scratch = Scratch::new(&format!("web-{name}"));
        let cache = Cache::open(&scratch.0.join("web"), &scratch.0.join("lock")).unwrap().unwrap();
        self.0.scratches.borrow_mut().push(scratch);
        cache
    }

    /// Everything, over this web. The name must not be used by another test.
    pub fn web(&self, name: &str) -> Web {
        self.web_for(name, Arc::default())
    }

    /// `web`, for someone who may have an account.
    pub fn web_for(&self, name: &str, account: Arc<Account>) -> Web {
        Web::new(self.broker(), self.cache(name), account)
    }

    /// A 4chan thread with a PNG in every post. Gives its address and those
    /// of the files.
    pub fn add_thread(&self, id: u64, files: usize) -> (String, Vec<String>) {
        let stamp = |index: usize| id * 1000 + index as u64 + 1;
        let post = |index: usize| {
            let (number, name) = (id + index as u64, format!("file-{}", index + 1));
            json!({"no": number, "tim": stamp(index), "filename": name, "ext": ".png", "w": 40, "h": 30})
        };
        let mut posts: Vec<Value> = (0..files).map(post).collect();
        posts[0]["sub"] = json!("Sample thread");
        let body = json!({ "posts": posts }).to_string();
        self.answer(&format!("https://a.4cdn.org/g/thread/{id}.json"), move |request| {
            if request.headers.iter().any(|header| header.0 == "if-modified-since") {
                return Answer {
                    status: 304,
                    ..Answer::default()
                };
            }
            let mut answer = Answer::new(200, "application/json", body.clone());
            answer
                .headers
                .push(("last-modified".into(), "Sun, 01 Nov 2026 12:00:00 GMT".into()));
            answer
        });
        let media: Vec<_> = (0..files)
            .map(|index| format!("https://i.4cdn.org/g/{}.png", stamp(index)))
            .collect();
        for (index, url) in media.iter().enumerate() {
            self.image(url);
            self.image(&format!("https://i.4cdn.org/g/{}s.jpg", stamp(index)));
        }
        (format!("https://boards.4chan.org/g/thread/{id}"), media)
    }

    /// An nhentai gallery, and the list of servers. Gives its address.
    pub fn add_nhentai_gallery(&self, id: u64, pages: usize) -> String {
        let media = id * 10;
        let page = |number: usize| {
            for (server, name) in [("i1", format!("{number}.png")), ("t1", format!("{number}t.png"))] {
                self.image(&format!("https://{server}.nhentai.net/galleries/{media}/{name}"));
            }
            json!({
                "number": number, "path": format!("galleries/{media}/{number}.png"), "width": 40, "height": 30,
                "thumbnail": format!("galleries/{media}/{number}t.png"),
            })
        };
        let gallery = json!({
            "id": id, "media_id": media.to_string(), "title": {"english": format!("Sample gallery {id}")},
            "pages": (1..=pages).map(page).collect::<Vec<_>>(),
        });
        let servers = json!({"image_servers": ["https://i1.nhentai.net"], "thumb_servers": ["https://t1.nhentai.net"]});
        let api = "https://nhentai.net/api/v2";
        self.route(
            &format!("{api}/galleries/{id}"),
            200,
            "application/json",
            &gallery.to_string(),
        );
        self.route(&format!("{api}/cdn"), 200, "application/json", &servers.to_string());
        format!("https://nhentai.net/g/{id}/")
    }

    /// An E-Hentai gallery with index pages of 20, whose images are at
    /// `https://images.hath.network/<id>/<page>.png`. Gives its address.
    pub fn add_e_hentai_gallery(&self, id: u64, pages: usize) -> String {
        let location = format!("https://e-hentai.org/g/{id}/abcdef1234/");
        for (index, first) in (1..=pages).step_by(20).enumerate() {
            let numbers = first..=pages.min(first + 19);
            let links = numbers.map(|page| {
                let (image_page, thumbnail) = (
                    format!("/s/abcdef/{id}-{page}"),
                    format!("https://ehgt.org/{id}/{page}.png"),
                );
                let image = format!("https://images.hath.network/{id}/{page}.png");
                self.image(&thumbnail);
                self.image(&image);
                let html = format!(r#"<html><body><img src="/logo.png"><img id="img" src="{image}"></body></html>"#);
                self.route(&format!("https://e-hentai.org{image_page}"), 200, "text/html", &html);
                format!(r#"<a href="{image_page}"><div style="background:url({thumbnail})"></div></a>"#)
            });
            let html = format!(r#"<div id="gdt">{}</div>"#, links.collect::<String>());
            let query = if index == 0 {
                String::new()
            } else {
                format!("?p={index}")
            };
            self.route(&format!("{location}{query}"), 200, "text/html", &html);
        }
        self.0.galleries.borrow_mut().insert(id, pages);
        let state = Rc::downgrade(&self.0);
        self.answer("https://api.e-hentai.org/api.php", move |request| {
            let body: Value = serde_json::from_str(request.json.as_deref().unwrap()).unwrap();
            let id = body["gidlist"][0][0].as_u64().unwrap();
            let state = state.upgrade().unwrap();
            let gallery = match state.galleries.borrow().get(&id) {
                Some(pages) => json!({"title": format!("Sample gallery {id}"), "filecount": pages.to_string()}),
                None => json!({"error": "Key missing, or incorrect key provided."}),
            };
            Answer::new(200, "text/html", json!({ "gmetadata": [gallery] }).to_string())
        });
        location
    }

    /// An ExHentai gallery with index pages of 40, for the account 42 with
    /// the hash "abcdef". Everyone else gets empty pages. Gives its address.
    pub fn add_ex_hentai_gallery(&self, id: u64, pages: usize) -> String {
        let location = format!("https://exhentai.org/g/{id}/abcdef1234/");
        let only_for_42 = |url: &str, body: String| {
            self.answer(url, move |request| {
                let cookie = request.headers.iter().find(|header| header.0 == "cookie");
                let known = cookie.is_some_and(|cookie| cookie.1.starts_with("ipb_member_id=42; ipb_pass_hash=abcdef"));
                let mut answer = Answer::new(200, "text/html", if known { body.clone() } else { String::new() });
                let igneous = if known { "0123ab" } else { "mystery" };
                answer.headers.push(("set-cookie".into(), format!("igneous={igneous}; path=/")));
                answer
            });
        };
        for (index, first) in (1..=pages).step_by(40).enumerate() {
            let links = (first..=pages.min(first + 39)).map(|page| {
                let thumbnail = format!("https://s.exhentai.org/t/{id}/{page}.jpg");
                let image = format!("https://images.hath.network/{id}/{page}.png");
                self.image(&thumbnail);
                self.image(&image);
                let html = format!(r#"<img id="img" src="{image}">"#);
                only_for_42(&format!("https://exhentai.org/s/abcdef/{id}-{page}"), html);
                format!(r#"<a href="/s/abcdef/{id}-{page}"><div style="background:url({thumbnail})"></div></a>"#)
            });
            let html = format!(r#"<div id="gdt">{}</div>"#, links.collect::<String>());
            let query = if index == 0 { String::new() } else { format!("?p={index}") };
            only_for_42(&format!("{location}{query}"), html);
        }
        let gallery = json!({"title": format!("Sample gallery {id}"), "filecount": pages.to_string()});
        only_for_42("https://s.exhentai.org/api.php", json!({ "gmetadata": [gallery] }).to_string());
        location
    }
}
