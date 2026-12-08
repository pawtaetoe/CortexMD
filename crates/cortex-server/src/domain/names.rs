// User names and device ids, which name conflict copies and handoff files (docs/02 §1).

// Keeps `<user>-<device>` ids, and the file names they go into, short.
const MAX_USER_CHARS: usize = 32;
const MAX_DEVICE_SLUG_CHARS: usize = 32;
// The slug of a device name with no letters or digits.
const FALLBACK_DEVICE_SLUG: &str = "device";
// The user name of a person whose name and address have no letters or digits.
const FALLBACK_USER_NAME: &str = "user";
// Keeps `@<slug>/` tool paths short.
const MAX_SPACE_SLUG_CHARS: usize = 32;
// The slug of a space whose name has no letters or digits.
const FALLBACK_SPACE_SLUG: &str = "space";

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

// ASCII letters and digits lowercased, every other run a single `-`, trimmed and capped
// at `max` characters; empty if `name` has no letters or digits.
fn slugify(name: &str, max: usize) -> String {
    let mut slug = String::new();
    for char in name.chars() {
        if char.is_ascii_alphanumeric() {
            slug.push(char.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= max {
            break;
        }
    }
    slug.trim_end_matches('-').to_owned()
}

// A device name as a slug (`"Alice's Laptop"` → `alice-s-laptop`).
pub fn device_slug(name: &str) -> String {
    let slug = slugify(name, MAX_DEVICE_SLUG_CHARS);
    if slug.is_empty() {
        FALLBACK_DEVICE_SLUG.to_owned()
    } else {
        slug
    }
}

// The `n`th candidate user name for a person called `name` with `email`: their name as a
// slug, else their address's local part, else `user`; then `-2`, `-3`, … within 32 chars.
pub fn user_name_candidate(name: &str, email: &str, n: u32) -> String {
    let local = email.split('@').next().unwrap_or_default();
    let base = [
        slugify(name, MAX_USER_CHARS),
        slugify(local, MAX_USER_CHARS),
    ]
    .into_iter()
    .find(|slug| !slug.is_empty())
    .unwrap_or_else(|| FALLBACK_USER_NAME.to_owned());
    numbered(&base, n, MAX_USER_CHARS)
}

// The `n`th candidate slug for a space called `name`: `team-alpha`, `team-alpha-2`, …;
// `space` for a name with no letters or digits (docs/06 §4, Tool Paths).
pub fn space_slug_candidate(name: &str, n: u32) -> String {
    let slug = slugify(name, MAX_SPACE_SLUG_CHARS);
    let base = if slug.is_empty() {
        FALLBACK_SPACE_SLUG
    } else {
        &slug
    };
    numbered(base, n, MAX_SPACE_SLUG_CHARS)
}

// `base` for the first candidate, then `base-n` cut to fit `max` characters.
fn numbered(base: &str, n: u32, max: usize) -> String {
    if n <= 1 {
        return base.to_owned();
    }
    let suffix = format!("-{n}");
    let kept = base[..base.len().min(max - suffix.len())].trim_end_matches('-');
    format!("{kept}{suffix}")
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
    fn user_names_come_from_the_name_then_the_address() {
        assert_eq!(user_name_candidate("Bob Smith", "b@x.io", 1), "bob-smith");
        assert_eq!(user_name_candidate("Zoë", "zoe@x.io", 1), "zo");
        assert_eq!(user_name_candidate("李", "li.wei@x.io", 1), "li-wei");
        assert_eq!(user_name_candidate("李", "王@x.io", 1), "user");
        assert_eq!(user_name_candidate("Bob", "b@x.io", 2), "bob-2");
        assert_eq!(user_name_candidate("Bob", "b@x.io", 10), "bob-10");
    }

    #[test]
    fn numbered_user_names_stay_valid_at_the_length_cap() {
        let long = "a".repeat(40);
        assert_eq!(user_name_candidate(&long, "x@y.z", 1), "a".repeat(32));
        let second = user_name_candidate(&long, "x@y.z", 2);
        assert_eq!(second, format!("{}-2", "a".repeat(30)));
        // A cut that would end in a dash drops it.
        let dashed = format!("{}-b{}", "a".repeat(28), "c".repeat(5));
        let numbered = user_name_candidate(&dashed, "x@y.z", 10);
        assert_eq!(numbered, format!("{}-10", "a".repeat(28)));
        for candidate in [second, numbered] {
            assert!(is_valid_user_name(&candidate), "{candidate}");
        }
    }

    #[test]
    fn space_slugs_are_kebab_names_numbered_after_the_first() {
        assert_eq!(space_slug_candidate("Team Alpha!", 1), "team-alpha");
        assert_eq!(space_slug_candidate("Team Alpha", 2), "team-alpha-2");
        assert_eq!(space_slug_candidate("☕", 1), "space");
        assert_eq!(space_slug_candidate("☕", 3), "space-3");
        assert_eq!(
            space_slug_candidate(&"x".repeat(40), 12),
            format!("{}-12", "x".repeat(29)),
        );
    }

    #[test]
    fn device_ids_count_up_after_the_first() {
        assert_eq!(device_id("alice", "laptop", 1), "alice-laptop");
        assert_eq!(device_id("alice", "laptop", 2), "alice-laptop-2");
    }
}
