//! Trang web cho điện thoại và máy chưa cài app.

use super::server::Response;

pub fn show(_languages: &str) -> Response {
    Response::empty(204)
}

pub fn icon() -> Response {
    Response::empty(204)
}
