//! `mockeca run` serves the sample project, as a CI would use it.

use std::{
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const SOON: Duration = Duration::from_secs(10);
const SHOP: &str = "https://api.cornermarket.test";

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/CornerMarket.mockeca")
}

/// A folder of its own for a test, which is also the home of the command: nothing of the user's
/// is read or written.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mockeca-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mockeca"));
        command.env("HOME", &self.0);
        command
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `mockeca run` serving the sample project.
struct Running {
    child: Child,
    address: SocketAddr,
    folder: Folder,
}

impl Running {
    fn start(name: &str, options: &[&str]) -> Self {
        let folder = Folder::new(name);
        let mut child = folder
            .command()
            .arg("run")
            .arg(sample())
            .args(["--port", "0", "--new-certificate"])
            .arg(folder.file("ca.pem"))
            .arg("--report")
            .arg(folder.file("report.json"))
            .args(options)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut errors = BufReader::new(child.stderr.take().unwrap());
        let mut line = String::new();
        errors.read_line(&mut line).unwrap();
        let address = line
            .strip_prefix("Listening on ")
            .and_then(|line| line.split(". ").next())
            .and_then(|address| address.parse().ok())
            .unwrap_or_else(|| panic!("did not start: {line}"));
        // Kept open, so that the command can still write to it.
        std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::sink()));
        Self {
            child,
            address,
            folder,
        }
    }

    /// A client that goes through the proxy and trusts the certificate of this run.
    fn client(&self) -> reqwest::Client {
        let pem = std::fs::read(self.folder.file("ca.pem")).unwrap();
        let proxy = reqwest::Proxy::all(format!("http://{}", self.address)).unwrap();
        reqwest::Client::builder()
            .proxy(proxy)
            .tls_certs_only([reqwest::Certificate::from_pem(&pem).unwrap()])
            .timeout(SOON)
            .build()
            .unwrap()
    }

    /// Stops it as Ctrl-C does, and gives back how it ended and its report.
    fn stop(mut self) -> (ExitStatus, serde_json::Value) {
        let id = self.child.id().to_string();
        let sent = Command::new("kill").args(["-INT", &id]).status().unwrap();
        assert!(sent.success());
        let started = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(started.elapsed() < SOON, "did not stop");
            std::thread::sleep(Duration::from_millis(20));
        };
        let report = std::fs::read(self.folder.file("report.json")).unwrap();
        (status, serde_json::from_slice(&report).unwrap())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn names<'a>(list: &'a serde_json::Value, key: &str) -> Vec<&'a str> {
    let items = list.as_array().unwrap().iter();
    items.map(|item| item[key].as_str().unwrap()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sample_project_is_served_and_reported() {
    let running = Running::start("serve", &[]);
    let client = running.client();
    let get = async |url: String| client.get(url).send().await.unwrap();

    let products = get(format!("{SHOP}/v1/products")).await;
    assert_eq!(products.status(), 200);
    assert_eq!(products.headers()["x-mockeca"], "Two products");
    assert!(products.text().await.unwrap().contains("\"price\": 8.9"));
    let order = get(format!("{SHOP}/v1/orders/1042")).await.text().await;
    assert!(order.unwrap().contains(r#""id": "1042""#));
    let stores = get(format!("{SHOP}/v1/stores")).await.bytes().await;
    let file = std::fs::read(sample().join("files/stores.json")).unwrap();
    assert_eq!(stores.unwrap(), file);
    // Plain HTTP too.
    let profile = get("http://api.cornermarket.test/v1/profile".to_owned()).await;
    assert_eq!(profile.status(), 200);
    let unknown = get(format!("{SHOP}/v1/nothing?token=abc")).await;
    assert_eq!(unknown.status(), 501);

    let (status, report) = running.stop();

    assert!(status.success(), "{status}");
    assert_eq!(
        names(&report["noMock"], "url"),
        ["https://api.cornermarket.test/v1/nothing"]
    );
    // By endpoint, then as the endpoint lists them.
    assert_eq!(
        names(&report["unusedMocks"], "mock"),
        [
            "delivered",
            "empty",
            "fresh",
            "expired",
            "approved",
            "declined"
        ],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scenario_of_the_project_can_be_chosen() {
    let running = Running::start("scenario", &["--scenario", "Everything down"]);
    let client = running.client();

    let orders = client.get(format!("{SHOP}/v1/orders/1")).send().await;
    let products = client.get(format!("{SHOP}/v1/products")).send().await;

    assert_eq!(orders.unwrap().status(), 500);
    assert!(products.is_err(), "{products:?}");
    let (status, report) = running.stop();
    assert!(status.success(), "{status}");
    assert!(report["noMock"].as_array().unwrap().is_empty());
}

#[test]
fn a_scenario_that_is_not_there_is_bad_usage() {
    let folder = Folder::new("missing");
    let output = folder
        .command()
        .arg("run")
        .arg(sample())
        .args(["--scenario", "Missing"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Everything down"), "{error}");
}
