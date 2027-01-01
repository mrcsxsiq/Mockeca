//! What a device gets from the proxy itself: the certificate to install, and nothing else.
//! Only the certificate goes out, which is public; its key never does.

use std::fmt::Write;

use http_body_util::Full;
use hudsucker::{
    Body,
    hyper::{Response, StatusCode, header},
};

/// The page at `path` of the proxy's own address. `agent` says what asks for it.
pub(super) fn page(path: &str, agent: &str, certificate_pem: &str) -> Response<Body> {
    let apple = ["iPhone", "iPad", "iPod"]
        .iter()
        .any(|device| agent.contains(device));
    match path {
        "/cert/ios" => profile(certificate_pem),
        "/cert/android" => certificate(certificate_pem),
        "/cert" if apple => profile(certificate_pem),
        "/cert" if agent.contains("Android") => certificate(certificate_pem),
        "/cert" => with(
            StatusCode::OK,
            "text/html; charset=utf-8",
            None,
            "<!doctype html><meta name=viewport content=\"width=device-width\">\
             <title>Mockeca certificate</title><p>Install the certificate of Mockeca:\
             <p><a href=/cert/ios>iPhone and iPad</a><p><a href=/cert/android>Android</a>"
                .to_owned(),
        ),
        _ => with(
            StatusCode::BAD_REQUEST,
            "text/plain; charset=utf-8",
            None,
            "This is the Mockeca proxy.\n".to_owned(),
        ),
    }
}

fn certificate(pem: &str) -> Response<Body> {
    with(
        StatusCode::OK,
        "application/x-x509-ca-cert",
        Some("mockeca-ca.crt"),
        pem.to_owned(),
    )
}

/// A configuration profile of iOS that carries the certificate.
fn profile(pem: &str) -> Response<Body> {
    // The body of a PEM file is the certificate in base64, which is what a profile holds.
    let data: String = pem.lines().filter(|line| !line.starts_with('-')).collect();
    let root = uuid(&data, 1);
    let whole = uuid(&data, 2);
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>PayloadContent</key>
  <array>
    <dict>
      <key>PayloadCertificateFileName</key>
      <string>mockeca-ca.cer</string>
      <key>PayloadContent</key>
      <data>{data}</data>
      <key>PayloadDisplayName</key>
      <string>Mockeca certificate</string>
      <key>PayloadIdentifier</key>
      <string>app.mockeca.certificate.root</string>
      <key>PayloadType</key>
      <string>com.apple.security.root</string>
      <key>PayloadUUID</key>
      <string>{root}</string>
      <key>PayloadVersion</key>
      <integer>1</integer>
    </dict>
  </array>
  <key>PayloadDescription</key>
  <string>Lets Mockeca on your Mac read the HTTPS traffic of this device. Remove it when you are done.</string>
  <key>PayloadDisplayName</key>
  <string>Mockeca</string>
  <key>PayloadIdentifier</key>
  <string>app.mockeca.certificate</string>
  <key>PayloadType</key>
  <string>Configuration</string>
  <key>PayloadUUID</key>
  <string>{whole}</string>
  <key>PayloadVersion</key>
  <integer>1</integer>
</dict>
</plist>
"#
    );
    with(
        StatusCode::OK,
        "application/x-apple-aspen-config",
        Some("mockeca.mobileconfig"),
        text,
    )
}

/// An identifier that stays the same for the same certificate, so that installing it again
/// replaces the profile.
fn uuid(data: &str, which: u8) -> String {
    // FNV-1a of 128 bits.
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in data.bytes().chain([which]) {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    let mut text = String::new();
    for (place, byte) in hash.to_be_bytes().iter().enumerate() {
        if matches!(place, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        let _ = write!(text, "{byte:02X}");
    }
    text
}

fn with(
    status: StatusCode,
    content_type: &str,
    file: Option<&str>,
    text: String,
) -> Response<Body> {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store");
    if let Some(file) = file {
        let disposition = format!("attachment; filename=\"{file}\"");
        response = response.header(header::CONTENT_DISPOSITION, disposition);
    }
    // The headers are all fixed and valid, so this does not fail.
    response
        .body(Body::from(Full::new(text.into())))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;

    use super::*;

    const PEM: &str = "-----BEGIN CERTIFICATE-----\nTU9DS0VDQQ==\n-----END CERTIFICATE-----\n";

    async fn read(path: &str, agent: &str) -> (StatusCode, String, String) {
        let response = page(path, agent, PEM);
        let status = response.status();
        let kind = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
        let kind = kind.to_owned();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, kind, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn each_device_gets_the_certificate_the_way_it_installs_it() {
        let (status, kind, profile) = read("/cert", "Mozilla/5.0 (iPhone; CPU iPhone OS)").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(kind, "application/x-apple-aspen-config");
        assert!(profile.contains("<data>TU9DS0VDQQ==</data>"), "{profile}");
        assert_eq!(profile, read("/cert/ios", "").await.2);

        let (_, kind, certificate) = read("/cert", "Mozilla/5.0 (Linux; Android 10; K)").await;
        assert_eq!(kind, "application/x-x509-ca-cert");
        assert_eq!(certificate, PEM);
        assert_eq!(certificate, read("/cert/android", "").await.2);

        let (status, kind, links) = read("/cert", "Mozilla/5.0 (Macintosh)").await;
        assert_eq!(
            (status, kind.starts_with("text/html")),
            (StatusCode::OK, true)
        );
        assert!(links.contains("/cert/ios") && links.contains("/cert/android"));

        assert_eq!(read("/", "").await.0, StatusCode::BAD_REQUEST);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn the_profile_is_a_property_list() {
        let (_, _, profile) = read("/cert/ios", "").await;
        let file =
            std::env::temp_dir().join(format!("mockeca-{}.mobileconfig", std::process::id()));
        std::fs::write(&file, profile).unwrap();

        let checked = std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&file)
            .status()
            .unwrap();

        std::fs::remove_file(file).unwrap();
        assert!(checked.success());
    }
}
