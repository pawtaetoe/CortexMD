use std::time::{SystemTime, UNIX_EPOCH};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub(crate) fn now_secs() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |elapsed| elapsed.as_secs() as i64)
}

// `2026-12-08T10:00:00Z`, as GitHub writes times, so the two compare as text.
pub(crate) fn iso(secs: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secs)
        .ok()
        .and_then(|at| at.format(&Rfc3339).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_as_github_does() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        // 20,795 days, then 10 h 40 min.
        assert_eq!(iso(1_796_726_400), "2026-12-08T10:40:00Z");
    }
}
