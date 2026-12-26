use super::super::session::windows::wait;
use super::{AGENT, Reply};
use std::time::Duration;
use windows::Foundation::Uri;
use windows::Web::Http::Filters::{
    HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior,
};
use windows::Web::Http::HttpClient;
use windows::core::{Error, HSTRING};

pub struct Client {
    http: HttpClient,
    limit: Duration,
}

impl Client {
    pub fn new(limit: Duration) -> Result<Self, Error> {
        let filter = HttpBaseProtocolFilter::new()?;
        filter.SetAllowUI(false)?;
        filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
        filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
        let http = HttpClient::Create(&filter)?;
        http.DefaultRequestHeaders()?
            .TryAppendWithoutValidation(&HSTRING::from("User-Agent"), &HSTRING::from(AGENT))?;
        Ok(Self { http, limit })
    }

    pub fn get(&self, url: &str) -> Result<Reply, Error> {
        let uri = Uri::CreateUri(&HSTRING::from(url))?;
        let response = wait!(self.http.GetAsync(&uri), self.limit)?;
        let code = response.StatusCode()?.0;
        let after = response
            .Headers()?
            .Lookup(&HSTRING::from("Retry-After"))
            .ok()
            .and_then(|s| s.to_string_lossy().trim().parse().ok());
        let body = wait!(response.Content()?.ReadAsStringAsync(), self.limit)?;
        Ok((code, after, body.to_string_lossy()))
    }
}
