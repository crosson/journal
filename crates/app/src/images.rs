//! Explicit checks for remote image links. Nothing is fetched while reading.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use image::{DynamicImage, GenericImageView, ImageReader, Limits};
use journal_core::{Id, hex::to_hex};
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING};
use serde::Serialize;
use tauri::State;
use tauri::Url;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

const MAX_URL_CHARS: usize = 4096;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 16_000_000;
const MAX_IMAGE_SIDE: u32 = 10_000;
const PREVIEW_SIDE: u32 = 1600;

#[derive(Debug, Serialize)]
pub struct CheckedImage {
    pub url: String,
    pub hash: String,
    pub width: u32,
    pub height: u32,
}

#[tauri::command]
pub async fn check_image(url: String) -> Reply<CheckedImage> {
    let (url, bytes, format) = download_image(&url).await?;
    let hash = to_hex(Id::hash_of(&bytes).digest());
    let decoded = decode_image(bytes, format).await?;
    let (width, height) = decoded.dimensions();
    Ok(CheckedImage {
        url: url.to_string(),
        hash,
        width,
        height,
    })
}

/// Re-fetch an image when the reader chooses to load it, compare its digest, then
/// return a static, resized PNG so the webview never decodes remote formats.
#[tauri::command]
pub async fn render_image(
    state: State<'_, AppState>,
    request_id: String,
    url: String,
    hash: String,
) -> Reply<tauri::ipc::Response> {
    if request_id.len() > 64 || request_id.is_empty() {
        return Err("Image request id is not valid.".into());
    }
    let mut canceled = state.start_image_request(request_id.clone())?;
    let result = if *canceled.borrow() {
        Err("Image load was canceled.".into())
    } else {
        tokio::select! {
            result = render_image_checked(url, hash) => result,
            _ = canceled.changed() => Err("Image load was canceled.".into()),
        }
    };
    state.finish_image_request(&request_id);
    result
}

#[tauri::command]
pub fn cancel_image(state: State<'_, AppState>, request_id: String) -> Reply<()> {
    if request_id.len() > 64 || request_id.is_empty() {
        return Err("Image request id is not valid.".into());
    }
    state.cancel_image_request(&request_id)
}

async fn render_image_checked(url: String, hash: String) -> Reply<tauri::ipc::Response> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("Image hash is not valid.".into());
    }
    let (_, bytes, format) = download_image(&url).await?;
    if to_hex(Id::hash_of(&bytes).digest()) != hash {
        return Err("The image has changed since it was checked.".into());
    }
    let preview = tokio::task::spawn_blocking(move || make_preview(&bytes, format))
        .await
        .map_err(|_| "Image preview stopped.")??;
    Ok(tauri::ipc::Response::new(preview))
}

async fn download_image(text: &str) -> Reply<(Url, Vec<u8>, image::ImageFormat)> {
    let url = image_url(text)?;
    let host = url.host_str().ok_or("Image link has no host.")?;
    let host = unbracket_host(host);
    let port = url
        .port_or_known_default()
        .ok_or("Image link has no port.")?;
    let (addresses, pin_host) = match host.parse::<IpAddr>() {
        Ok(ip) => (vec![SocketAddr::new(ip, port)], None),
        Err(_) => {
            let resolved = tokio::time::timeout(
                Duration::from_secs(5),
                tokio::net::lookup_host((host, port)),
            )
            .await
            .map_err(|_| "Image host lookup timed out.")?
            .map_err(|_| "Could not look up the image host.")?
            .collect();
            (resolved, Some(host))
        }
    };
    if addresses.is_empty() || addresses.iter().any(|address| !is_public(address.ip())) {
        return Err("Image host must use public internet addresses.".into());
    }

    let builder = image_client_builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15));
    let builder = match pin_host {
        Some(host) => builder.resolve_to_addrs(host, &addresses),
        None => builder,
    };
    let client = builder
        .build()
        .map_err(|_| "Could not prepare the image check.")?;
    let mut response = client
        .get(url.clone())
        .header(ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(|_| "Image could not be fetched. Redirects are not followed.")?;
    if !response.status().is_success() {
        return Err("Image server did not return an image.".into());
    }
    if response
        .headers()
        .get(CONTENT_ENCODING)
        .is_some_and(|value| value.as_bytes() != b"identity")
    {
        return Err("Image server returned encoded content.".into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_IMAGE_BYTES as u64)
    {
        return Err("Image is too large (over 10 MiB).".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Image download failed.")?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
            return Err("Image is too large (over 10 MiB).".into());
        }
        bytes.extend_from_slice(&chunk);
    }

    let format = image::guess_format(&bytes).map_err(|_| "This is not a supported image.")?;
    let expected =
        extension_format(url.path()).ok_or("Use a PNG, JPG, GIF, or WebP image link.")?;
    if format != expected {
        return Err("The image file type does not match its link.".into());
    }

    Ok((url, bytes, format))
}

async fn decode_image(bytes: Vec<u8>, format: image::ImageFormat) -> Reply<DynamicImage> {
    tokio::task::spawn_blocking(move || decode_image_sync(&bytes, format))
        .await
        .map_err(|_| "Image decoder stopped.")?
}

/// reqwest panics if no TLS crypto provider is set, so set ours first.
/// We use ring, like iroh, so the app has one crypto library.
fn image_client_builder() -> reqwest::ClientBuilder {
    // An error only means a provider is already set, which is fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
}

fn decode_image_sync(bytes: &[u8], format: image::ImageFormat) -> Reply<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.limits(limits);
    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.decode()))
        .map_err(|_| "Image could not be read safely.")?
        .map_err(|_| "Image could not be read.")?;
    let (width, height) = decoded.dimensions();
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("Image is too large (over 16 megapixels).".into());
    }
    Ok(decoded)
}

fn make_preview(bytes: &[u8], format: image::ImageFormat) -> Reply<Vec<u8>> {
    let image = decode_image_sync(bytes, format)?;
    // thumbnail also grows small images, so only shrink big ones.
    let preview = if image.width() > PREVIEW_SIDE || image.height() > PREVIEW_SIDE {
        image.thumbnail(PREVIEW_SIDE, PREVIEW_SIDE)
    } else {
        image
    };
    let mut png = std::io::Cursor::new(Vec::new());
    preview
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|_| "Image preview could not be made.")?;
    Ok(png.into_inner())
}

fn image_url(text: &str) -> Reply<Url> {
    if text.chars().count() > MAX_URL_CHARS {
        return Err("Image link is too long.".into());
    }
    let url = Url::parse(text.trim()).map_err(|_| "Image link is not a valid URL.")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Images must use an HTTPS link without a user name or password.".into());
    }
    extension_format(url.path()).ok_or("Use a PNG, JPG, GIF, or WebP image link.")?;
    Ok(url)
}

fn extension_format(path: &str) -> Option<image::ImageFormat> {
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some(image::ImageFormat::Png),
        "jpg" | "jpeg" => Some(image::ImageFormat::Jpeg),
        "gif" => Some(image::ImageFormat::Gif),
        "webp" => Some(image::ImageFormat::WebP),
        _ => None,
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            if let Some(ipv4) = ip.to_ipv4_mapped() {
                return is_public_v4(ipv4);
            }
            let segments = ip.segments();
            let public_special = [1, 2, 3]
                .iter()
                .any(|tail| ip == Ipv6Addr::new(0x2001, 1, 0, 0, 0, 0, 0, *tail))
                || (segments[0] == 0x2001
                    && (segments[1] == 3
                        || (segments[1] == 4 && segments[2] == 0x0112)
                        || (segments[1] == 0x20 && (segments[2] & 0xfff0) == 0)
                        || (segments[1] == 0x30 && (segments[2] & 0xfff0) == 0)))
                || (segments[0] == 0x2620 && segments[1] == 0x004f && segments[2] == 0x8000);
            public_special
                || ((segments[0] & 0xe000) == 0x2000
                    && !(segments[0] == 0x2001 && segments[1] <= 0x01ff)
                    && !(segments[0] == 0x2001 && segments[1] == 0x0db8)
                    && segments[0] != 0x2002
                    && !(segments[0] == 0x3fff && (segments[1] & 0xfff0) == 0)
                    && segments[0] != 0x5f00)
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    if ip == Ipv4Addr::new(192, 0, 0, 9) || ip == Ipv4Addr::new(192, 0, 0, 10) {
        return true;
    }
    const NON_PUBLIC: [([u8; 4], u8); 15] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 2, 0], 24),
        ([192, 88, 99, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([224, 0, 0, 0], 4),
        ([240, 0, 0, 0], 4),
    ];
    !NON_PUBLIC
        .iter()
        .any(|(network, prefix)| matches_v4_prefix(ip, *network, *prefix))
}

fn matches_v4_prefix(ip: Ipv4Addr, network: [u8; 4], prefix: u8) -> bool {
    let mask = u32::MAX << (32 - prefix);
    u32::from(ip) & mask == u32::from(Ipv4Addr::from(network)) & mask
}

fn unbracket_host(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::{
        extension_format, image_client_builder, image_url, is_public, make_preview, unbracket_host,
    };
    use std::net::IpAddr;

    #[test]
    fn image_client_builds_with_ring() {
        assert!(image_client_builder().https_only(true).build().is_ok());
    }

    #[test]
    fn small_images_are_not_made_bigger() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 3)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let preview = make_preview(png.get_ref(), image::ImageFormat::Png).unwrap();
        let shown = image::load_from_memory(&preview).unwrap();
        assert_eq!((shown.width(), shown.height()), (2, 3));
    }

    #[test]
    fn accepts_only_https_image_links_with_known_extensions() {
        assert!(image_url("https://images.example/picture.webp").is_ok());
        for url in [
            "http://images.example/picture.png",
            "https://images.example/picture.svg",
            "https://user@images.example/picture.png",
        ] {
            assert!(image_url(url).is_err(), "{url}");
        }
        assert_eq!(extension_format("/x.GIF"), Some(image::ImageFormat::Gif));
    }

    #[test]
    fn rejects_non_public_addresses() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.1.1",
            "192.0.2.1",
            "192.0.0.8",
            "198.51.100.1",
            "203.0.113.1",
            "192.88.99.1",
            "198.19.1.1",
            "::1",
            "fc00::1",
            "2001:db8::1",
            "2002::1",
            "3fff::1",
        ] {
            assert!(!is_public(address.parse::<IpAddr>().unwrap()));
        }
        assert!(is_public("1.1.1.1".parse().unwrap()));
        assert!(is_public("2606:4700:4700::1111".parse().unwrap()));
        for address in [
            "192.0.0.9",
            "192.0.0.10",
            "192.0.1.1",
            "192.88.1.1",
            "192.2.1.1",
            "198.51.99.1",
            "203.0.1.1",
        ] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
        assert!(is_public("2001:1::1".parse().unwrap()));
        assert!(!is_public("2001:1::4".parse().unwrap()));
    }

    #[test]
    fn ipv6_url_hosts_are_unbracketed_for_address_parsing() {
        let url = image_url("https://[2606:4700:4700::1111]/image.png").unwrap();
        assert_eq!(
            unbracket_host(url.host_str().unwrap()),
            "2606:4700:4700::1111"
        );
        assert!(is_public(
            unbracket_host(url.host_str().unwrap()).parse().unwrap()
        ));
    }
}
