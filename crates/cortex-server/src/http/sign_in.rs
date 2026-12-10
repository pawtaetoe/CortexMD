// `POST /api/v1/signin { email }` (docs/06 §3), Forgot password: always `202` with no body,
// so it never says whether an address has an account. The address is only queued; the lookup
// and the reset email happen off the request path (`domain::sign_in`). Rate-limited per
// client IP and address.

use std::net::SocketAddr;
use std::time::Instant;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;

use crate::domain::client_ip::IpKey;
use crate::http::{ApiError, AppState};

// The longest address mail can carry (RFC 5321); longer ones are answered but not counted.
const MAX_EMAIL_CHARS: usize = 254;

#[derive(Deserialize)]
pub struct SignInRequest {
    email: String,
}

pub async fn sign_in(
    State(state): State<AppState>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<SignInRequest>,
) -> Result<StatusCode, ApiError> {
    let Some(queue) = &state.sign_ins else {
        return Err(ApiError::denied(
            "This server can't send email. Ask its admin for an invite link.",
        ));
    };
    let now = Instant::now();
    let ip = IpKey::of(state.proxy.client_ip(&headers, socket));
    state
        .sign_in_ip_limit
        .check(ip, now)
        .map_err(ApiError::RateLimited)?;
    if let Some(email) = address_key(&request.email) {
        state
            .sign_in_address_limit
            .check(email.clone(), now)
            .map_err(ApiError::RateLimited)?;
        queue.request(email);
    }
    Ok(StatusCode::ACCEPTED)
}

// An address as rate limits count it: trimmed and lower-cased; `None` when too long for mail.
pub(super) fn address_key(email: &str) -> Option<String> {
    let email = email.trim().to_ascii_lowercase();
    (email.len() <= MAX_EMAIL_CHARS).then_some(email)
}
