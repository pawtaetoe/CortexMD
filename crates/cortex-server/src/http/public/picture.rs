// The document the web view shows one web image in, once the reader pressed Load images. The
// page's own policy reaches no other website; this one reaches https images and nothing else.
// - It holds no address: only the page around it, from this origin, can send it one.
// - Its origin is opaque, so it reaches neither that page nor its cookies and storage.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::domain::secrets::random_hex;

const PICTURE: &str = include_str!("picture.html");
// Image requests carry no cookies, in browsers that know it.
const EMBEDDER: (&str, &str) = ("cross-origin-embedder-policy", "credentialless");

// `GET /s/_assets/picture`.
pub async fn picture() -> Response {
    let nonce = match random_hex(16) {
        Ok(nonce) => nonce,
        Err(error) => {
            tracing::error!(%error, "Can't make a picture's nonce");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let csp = format!(
        "default-src 'none'; img-src https:; script-src 'nonce-{nonce}'; \
         style-src 'nonce-{nonce}'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'self'; sandbox allow-scripts"
    );
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, csp.as_str()),
        ],
        [EMBEDDER],
        PICTURE.replace("{nonce}", &nonce),
    )
        .into_response()
}
