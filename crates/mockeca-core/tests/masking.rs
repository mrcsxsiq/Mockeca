//! Nothing captured that is secret reaches a file (SPEC section 9).

use std::{collections::BTreeMap, fs, path::Path};

use mockeca_core::{
    mask::{HIDDEN, Mask},
    project::{Endpoint, Match, Project, Respond, Stops, VERSION},
};

fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
    pairs.iter().map(owned).collect()
}

#[test]
fn headers_are_hidden_by_name_whatever_their_case() {
    let mask = Mask::with(&["X-Session".to_owned()]);

    let masked = mask.headers(&headers(&[
        ("Authorization", "Bearer abc"),
        ("SET-COOKIE", "session=abc"),
        ("x-session", "abc"),
        ("Accept", "application/json"),
    ]));

    assert_eq!(
        masked,
        headers(&[
            ("Authorization", HIDDEN),
            ("SET-COOKIE", HIDDEN),
            ("x-session", HIDDEN),
            ("Accept", "application/json"),
        ])
    );
}

#[test]
fn json_keys_are_hidden_at_any_depth_and_nothing_else_changes() {
    let body = r#"{
  "user": {"name": "Ana", "Password": "123", "cpf": 12345678901},
  "cards": [{"cartao": {"number": "4111"}, "limit": 8.90}],
  "id": 9007199254740993
}"#;

    let masked = Mask::default().body(body);

    assert_eq!(
        masked,
        r#"{
  "user": {"name": "Ana", "Password": "(hidden)", "cpf": "(hidden)"},
  "cards": [{"cartao": "(hidden)", "limit": 8.90}],
  "id": 9007199254740993
}"#
    );
}

#[test]
fn queries_and_forms_are_hidden_by_name() {
    let mask = Mask::default();

    assert_eq!(
        mask.target("/v1/orders?page=2&access%5Ftoken=abc&flag"),
        "/v1/orders?page=2&access%5Ftoken=(hidden)&flag"
    );
    assert_eq!(mask.target("/v1/orders"), "/v1/orders");
    assert_eq!(
        mask.body("user=ana&password=123"),
        "user=ana&password=(hidden)"
    );
    assert_eq!(mask.body("<p>password=123</p>"), "<p>password=123</p>");
}

#[test]
fn a_saved_project_holds_no_captured_secret() {
    let folder = std::env::temp_dir().join(format!("mockeca-masking-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let mock = Mask::default().mock(
        "captured",
        "Captured",
        200,
        &headers(&[
            ("Set-Cookie", "session=s3cr3t-cookie"),
            ("Content-Encoding", "gzip"),
            ("Content-Type", "application/json"),
        ]),
        r#"{"access_token": "s3cr3t-token", "expires_in": 3600}"#,
    );
    assert_eq!(
        mock.headers,
        headers(&[("Set-Cookie", HIDDEN), ("Content-Type", "application/json")])
    );
    let endpoint = Endpoint {
        version: VERSION,
        method: "POST".to_owned(),
        host: None,
        path: "/v1/auth/refresh".to_owned(),
        matching: Match::Path,
        respond: Respond::default(),
        breakpoint: Stops::default(),
        mocks: vec![mock],
    };
    let project = Project {
        endpoints: BTreeMap::from([("refresh".to_owned(), endpoint)]),
        ..Project::default()
    };

    project.save(&folder).unwrap();

    let saved = everything_in(&folder);
    assert!(saved.contains("expires_in"));
    assert!(!saved.contains("s3cr3t"), "{saved}");
    fs::remove_dir_all(&folder).unwrap();
}

fn everything_in(folder: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            text.push_str(&everything_in(&path));
        } else {
            text.push_str(&fs::read_to_string(path).unwrap());
        }
    }
    text
}

#[test]
fn a_project_adds_names_to_hide_and_a_default_one_stays() {
    let mut project = Project::default();

    project.set_hidden(" X-Session ", true);
    project.set_hidden("x-session", true);
    project.set_hidden("Authorization", true);
    project.set_hidden("  ", true);
    assert_eq!(project.settings.mask, ["x-session"]);

    project.set_hidden("authorization", false);
    assert!(Mask::with(&project.settings.mask).hides("Authorization"));

    project.set_hidden("X-SESSION", false);
    assert!(project.settings.mask.is_empty());
}
