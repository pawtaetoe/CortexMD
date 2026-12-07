// User names and device ids, which name conflict copies and handoff files (docs/02 §1).

// Keeps `<user>-<device>` ids, and the file names they go into, short.
const MAX_USER_CHARS: usize = 32;
const MAX_DEVICE_SLUG_CHARS: usize = 32;
// The slug of a device name with no letters or digits.
const FALLBACK_DEVICE_SLUG: &str = "device";

// Whether `name` can be a user name: 1–32 of `a-z`, `0-9` and inner single `-`.
pub fn is_valid_user_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_USER_CHARS
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

// A device name as a slug: ASCII letters and digits lowercased, every other run a single
// `-`, trimmed and capped (`"Alice's Laptop"` → `alice-s-laptop`).
pub fn device_slug(name: &str) -> String {
    let mut slug = String::new();
    for char in name.chars() {
        if char.is_ascii_alphanumeric() {
            slug.push(char.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= MAX_DEVICE_SLUG_CHARS {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        FALLBACK_DEVICE_SLUG.to_owned()
    } else {
        slug.to_owned()
    }
}

// The `n`th candidate device id for `user` and `slug`: `alice-laptop`, `alice-laptop-2`, …
pub fn device_id(user: &str, slug: &str, n: u32) -> String {
    if n <= 1 {
        format!("{user}-{slug}")
    } else {
        format!("{user}-{slug}-{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names_are_short_lowercase_kebab() {
        for good in ["alice", "a", "bob-2", &"a".repeat(32)] {
            assert!(is_valid_user_name(good), "{good}");
        }
        for bad in [
            "",
            "Alice",
            "-alice",
            "alice-",
            "al--ice",
            "al ice",
            "al.ice",
            "ålice",
            &"a".repeat(33),
        ] {
            assert!(!is_valid_user_name(bad), "{bad}");
        }
    }

    #[test]
    fn device_names_become_slugs() {
        assert_eq!(device_slug("Alice's Laptop"), "alice-s-laptop");
        assert_eq!(device_slug("  Pixel 9 Pro!  "), "pixel-9-pro");
        assert_eq!(device_slug("Téléphone"), "t-l-phone");
        assert_eq!(device_slug("📱"), "device");
        assert_eq!(device_slug(""), "device");
        assert_eq!(device_slug(&"x".repeat(80)).len(), 32);
        assert_eq!(
            device_slug(&format!("{} y", "x".repeat(31))),
            "x".repeat(31)
        );
    }

    #[test]
    fn device_ids_count_up_after_the_first() {
        assert_eq!(device_id("alice", "laptop", 1), "alice-laptop");
        assert_eq!(device_id("alice", "laptop", 2), "alice-laptop-2");
    }
}
