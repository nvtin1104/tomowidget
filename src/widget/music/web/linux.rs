use super::{AGENT, Reply};
use std::time::Duration;
use ureq::{Agent, Error};

pub struct Client(Agent);

impl Client {
    pub fn new(limit: Duration) -> Result<Self, Error> {
        Self::accepting(limit, "*/*")
    }

    /// Chỉ nhận câu trả lời thuộc loại `kind`.
    pub fn accepting(limit: Duration, kind: &str) -> Result<Self, Error> {
        let config = Agent::config_builder()
            .accept(kind)
            .https_only(true)
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            .user_agent(AGENT)
            .build();
        Ok(Self(config.into()))
    }

    pub fn get(&self, url: &str) -> Result<Reply, Error> {
        let mut response = self.0.get(url).call()?;
        let after = response.headers().get("Retry-After");
        let after = after.and_then(|v| v.to_str().ok()?.trim().parse().ok());
        let body = response.body_mut().read_to_string()?;
        Ok((response.status().as_u16().into(), after, body))
    }

    /// Nội dung không quá `max` byte.
    pub fn bytes(&self, url: &str, max: u64) -> Result<Vec<u8>, Error> {
        let mut response = self.0.get(url).call()?;
        if !response.status().is_success() {
            return Err(Error::StatusCode(response.status().as_u16()));
        }
        response.body_mut().with_config().limit(max).read_to_vec()
    }
}
