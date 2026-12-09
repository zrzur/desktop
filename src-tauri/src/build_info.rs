//! Version, commit and tag of this build (was `src/native/buildInfo.ts`),
//! from `build.rs`. The About panel and the tray's "Source code" link to the
//! exact source of the running build (AGPL section 13).

pub const VERSION: &str = env!("ZRZUR_BUILD_VERSION");
pub const COMMIT: &str = env!("ZRZUR_BUILD_COMMIT");
pub const TAG: &str = env!("ZRZUR_BUILD_TAG");
pub const REPO: &str = "https://github.com/zrzur/desktop";

pub fn source_url_of(tag: &str, commit: &str) -> String {
    let reference = if !tag.is_empty() { tag } else { commit };
    if reference.is_empty() {
        REPO.to_string()
    } else {
        let encoded: String = url::form_urlencoded::byte_serialize(reference.as_bytes()).collect();
        format!("{REPO}/tree/{encoded}")
    }
}

pub fn source_url() -> String {
    source_url_of(TAG, COMMIT)
}

pub fn short_commit() -> &'static str {
    &COMMIT[..COMMIT.len().min(7)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_link_names_the_tag_else_the_commit() {
        assert_eq!(
            source_url_of("v26.3.3", "abc"),
            "https://github.com/zrzur/desktop/tree/v26.3.3"
        );
        assert_eq!(
            source_url_of("", "abc123"),
            "https://github.com/zrzur/desktop/tree/abc123"
        );
        assert_eq!(source_url_of("", ""), "https://github.com/zrzur/desktop");
        assert!(VERSION.split('.').count() >= 3);
    }
}
