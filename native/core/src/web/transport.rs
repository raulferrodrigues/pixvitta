//! Sends one request over HTTPS. Only the broker calls it, so nothing gets
//! around the limits.

use super::{Error, Result};
use futures_util::future::LocalBoxFuture;
use futures_util::stream::{LocalBoxStream, StreamExt};
use std::time::Duration;

/// The most a response may hold to be read into memory. Files are streamed to
/// the cache instead.
const MAX_TEXT: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// Makes it a POST of this JSON.
    pub json: Option<String>,
}

impl Request {
    pub fn get(url: impl Into<String>, accept: &str) -> Request {
        Request {
            url: url.into(),
            headers: vec![("accept", accept.to_string())],
            json: None,
        }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Request {
        self.headers.push((name, value.into()));
        self
    }
}

pub struct Response {
    pub status: u16,
    /// Names are in lower case.
    pub headers: Vec<(String, String)>,
    pub body: LocalBoxStream<'static, std::io::Result<Vec<u8>>>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|header| header.0 == name)
            .map(|header| header.1.as_str())
    }

    /// Without its parameters, in lower case.
    pub fn content_type(&self) -> Option<String> {
        let value = self
            .header("content-type")?
            .split(';')
            .next()?
            .trim()
            .to_ascii_lowercase();
        (!value.is_empty()).then_some(value)
    }

    pub async fn bytes(mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        while let Some(chunk) = self.body.next().await {
            bytes.extend(chunk.map_err(|error| Error::unavailable(format!("the response broke off: {error}")))?);
            if bytes.len() > MAX_TEXT {
                return Err(Error::invalid_response("the response is too long"));
            }
        }
        Ok(bytes)
    }

    pub async fn text(self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes().await?).into_owned())
    }
}

/// Dropping the future, or the response's body, ends the request.
pub trait Transport {
    fn send(&self, request: Request) -> LocalBoxFuture<'static, Result<Response>>;
}

pub struct Https {
    client: reqwest::Client,
    /// Where the fake web answers, when testing.
    test_port: Option<u16>,
}

impl Https {
    /// With a `test_port`, `https://host/path` goes to
    /// `http://127.0.0.1:port/host/path` instead, and nothing leaves this
    /// machine.
    pub fn new(test_port: Option<u16>) -> Result<Https> {
        let client = reqwest::Client::builder()
            .user_agent(super::USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            // By default it sends a request again, at once, when a server
            // turns it away before looking at it.
            .retry(reqwest::retry::never())
            .https_only(test_port.is_none())
            .connect_timeout(Duration::from_secs(15));
        let client = if test_port.is_some() { client.no_proxy() } else { client };
        let client = client
            .build()
            .map_err(|error| Error::unavailable(format!("no HTTPS: {error}")))?;
        Ok(Https { client, test_port })
    }
}

impl Transport for Https {
    fn send(&self, request: Request) -> LocalBoxFuture<'static, Result<Response>> {
        let url = match (self.test_port, request.url.strip_prefix("https://")) {
            (Some(port), Some(rest)) => format!("http://127.0.0.1:{port}/{rest}"),
            _ => request.url,
        };
        let mut builder = match request.json {
            Some(body) => self
                .client
                .post(url)
                .header("content-type", "application/json")
                .body(body),
            None => self.client.get(url),
        };
        for (name, value) in request.headers {
            builder = builder.header(name, value);
        }
        Box::pin(async move {
            let response = builder
                .send()
                .await
                .map_err(|error| Error::unavailable(format!("no answer: {error}")))?;
            let text = |value: &reqwest::header::HeaderValue| String::from_utf8_lossy(value.as_bytes()).into_owned();
            Ok(Response {
                status: response.status().as_u16(),
                headers: response
                    .headers()
                    .iter()
                    .map(|(name, value)| (name.to_string(), text(value)))
                    .collect(),
                body: response
                    .bytes_stream()
                    .map(|chunk| chunk.map(|chunk| chunk.to_vec()).map_err(std::io::Error::other))
                    .boxed_local(),
            })
        })
    }
}
