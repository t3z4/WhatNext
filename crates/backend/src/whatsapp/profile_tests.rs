//! Tests for the profile translation (split from profile.rs).
use super::*;

// The USync response types are `#[non_exhaustive]` in the
// library, so no response fixture can be constructed here;
// `about_from_usync` is covered by compilation against the
// pinned library types and by the live retest, not by a
// fixture test. What can be proven offline is the download
// gate: a URL the gate refuses must yield no picture and no
// request.
#[test]
fn picture_download_refuses_urls_the_gate_rejects() {
    assert_eq!(download_picture("http://8.8.8.8/pic.jpg"), None);
    assert_eq!(download_picture("https://127.0.0.1/pic.jpg"), None);
    assert_eq!(download_picture("https://10.0.0.5/pic.jpg"), None);
    assert_eq!(download_picture("not a url"), None);
}

#[test]
fn a_channel_picture_path_resolves_verbatim_on_the_media_host() {
    assert_eq!(
        channel_picture_url("mmg.whatsapp.net", "/v/t61.24694-24/pic.enc?ccb=11-4&oh=abc&oe=def")
            .as_deref(),
        Some("https://mmg.whatsapp.net/v/t61.24694-24/pic.enc?ccb=11-4&oh=abc&oe=def")
    );
}

#[test]
fn a_channel_picture_path_cannot_leave_the_media_host() {
    for path in [
        "https://evil.example/pic.jpg",
        "//evil.example/pic.jpg",
        "/\\evil.example/pic.jpg",
        "/v/pic.jpg#fragment",
        "/v/pic .jpg",
        "/v/../pic.jpg",
        "v/pic.jpg",
        "",
    ] {
        assert_eq!(channel_picture_url("mmg.whatsapp.net", path), None, "{path}");
    }
}

#[test]
fn a_non_image_download_never_settles_as_the_picture() {
    // The contact, group and community lookup shares
    // the channel rule: image bytes land with their
    // server ID, and an error page, an empty body or a
    // failed download stays retryable instead of
    // caching as the picture behind the silhouette.
    let id = Some("pic-1".to_owned());
    match avatar_outcome_from_download(id.clone(), Some(vec![0xFF, 0xD8, 0xFF, 0xE0])) {
        AvatarOutcome::Bytes { picture_id, bytes } => {
            assert_eq!(picture_id, id);
            assert_eq!(bytes, [0xFF, 0xD8, 0xFF, 0xE0]);
        }
        _ => panic!("image bytes land as the picture"),
    }
    for downloaded in [Some(b"<html>error</html>".to_vec()), Some(Vec::new()), None] {
        assert!(matches!(
            avatar_outcome_from_download(id.clone(), downloaded),
            AvatarOutcome::Unavailable
        ));
    }
}

#[test]
fn only_image_bytes_count_as_a_channel_picture() {
    assert!(is_image_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(is_image_bytes(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
    assert!(is_image_bytes(b"RIFF\x04\x00\x00\x00WEBP"));
    assert!(!is_image_bytes(b"<html>not a picture</html>"));
    assert!(!is_image_bytes(&[]));
}
