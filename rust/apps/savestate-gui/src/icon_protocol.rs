//! Game icons for the page: `<img src="http://icon.localhost/<profile
//! id>?size=32&v=<key>">` (`icon://localhost/...` on Linux). The page
//! shows the list at once and each icon arrives when it is ready, read on
//! a background thread, without going through JSON. `&automatic` asks for
//! the icon without the custom one (the editor after "Reset").

use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::AppState;

pub const SCHEME: &str = "icon";
const DEFAULT_SIZE: u32 = 32;

#[allow(clippy::needless_pass_by_value, reason = "the shape Tauri asks for")]
pub fn handle<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let service = context.app_handle().state::<AppState>().service.clone();
    let (profile, size, automatic) = parse(request.uri().path(), request.uri().query());
    tauri::async_runtime::spawn_blocking(move || {
        let png = service.ok().and_then(|service| {
            let icon = if automatic {
                service.automatic_icon(&profile, size)
            } else {
                service.profile_icon(&profile, size)
            };
            icon.ok().flatten()
        });
        responder.respond(answer(png));
    });
}

/// The profile id, the size asked for, and `automatic`. Ids need no decoding.
fn parse(path: &str, query: Option<&str>) -> (String, u32, bool) {
    let query = query.unwrap_or_default();
    let size = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("size=")?.parse().ok())
        .unwrap_or(DEFAULT_SIZE);
    let automatic = query.split('&').any(|pair| pair == "automatic");
    (path.trim_start_matches('/').to_string(), size, automatic)
}

fn answer(png: Option<Vec<u8>>) -> Response<Vec<u8>> {
    let status = if png.is_some() {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    let mut response = Response::new(png.unwrap_or_default());
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("image/png"),
    );
    // The address changes with the icon (`v`); a few minutes keep the
    // table from flickering when it is drawn again.
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("max-age=300"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_of_an_icon() {
        assert_eq!(
            parse("/0f-1", Some("v=ab&size=48")),
            ("0f-1".to_string(), 48, false)
        );
        assert_eq!(
            parse("/0f-1", Some("size=48&v=auto&automatic")),
            ("0f-1".to_string(), 48, true)
        );
        assert_eq!(
            parse("/0f-1", None),
            ("0f-1".to_string(), DEFAULT_SIZE, false)
        );
        assert_eq!(
            parse("/", Some("size=x")),
            (String::new(), DEFAULT_SIZE, false)
        );
        assert_eq!(answer(None).status(), StatusCode::NOT_FOUND);
    }
}
