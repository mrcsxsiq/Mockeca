//! Which endpoint a request is (SPEC sections 3 and 4).

use std::collections::BTreeMap;

use mockeca_core::{
    matching::{Call, Matcher, PathPattern},
    project::{Endpoint, Match, Respond, Stops, VERSION},
};

fn endpoint(method: &str, host: Option<&str>, path: &str, matching: Match) -> Endpoint {
    Endpoint {
        version: VERSION,
        method: method.to_owned(),
        host: host.map(str::to_owned),
        path: path.to_owned(),
        matching,
        respond: Respond::default(),
        breakpoint: Stops::default(),
        mocks: Vec::new(),
    }
}

fn plain(method: &str, path: &str) -> Endpoint {
    endpoint(method, None, path, Match::Path)
}

fn matcher(endpoints: &[(&str, Endpoint)]) -> Matcher {
    let endpoints = endpoints
        .iter()
        .map(|(id, endpoint)| ((*id).to_owned(), endpoint.clone()));
    Matcher::new(&endpoints.collect::<BTreeMap<_, _>>())
}

fn call<'a>(method: &'a str, path: &'a str) -> Call<'a> {
    let (path, query)   =   path.split_once('?').unwrap_or((path, ""));
    Call {
        method,
        host: "api.cornermarket.example",
        path,
        query,
        body: "",
    }
}

fn found(matcher: &Matcher, call: &Call) -> Option<String> {
    matcher.find(call).map(|found| found.id)
}

#[test]
fn a_parameter_takes_one_segment_and_a_star_anything() {
    let order = PathPattern::new("/v1/orders/:id");
    let products = PathPattern::new("/v1/products*");
    let file = PathPattern::new("/files/:name.json");

    assert_eq!(order.matches("/v1/orders/10%2042").unwrap()["id"], "10 42");
    assert!(order.matches("/v1/orders").is_none());
    assert!(order.matches("/v1/orders/1/items").is_none());
    assert!(order.matches("/api/v1/orders/1").is_none());
    for path in ["/v1/products", "/v1/products/7/photo", "/v1/products-new"] {
        assert!(products.matches(path).is_some(), "{path}");
    }
    assert_eq!(file.matches("/files/a.json").unwrap()["name"], "a");
    assert!(file.matches("/files/a-json").is_none());
}

#[test]
fn the_more_specific_pattern_wins_then_the_order_of_the_project() {
    let matcher = matcher(&[
        ("a-all", plain("GET", "/*")),
        ("b-any-of-v1", plain("GET", "/v1/*")),
        ("c-by-id", plain("GET", "/v1/orders/:id")),
        ("d-latest", plain("GET", "/v1/orders/latest")),
        ("e-same-again", plain("GET", "/v1/orders/:number")),
    ]);

    let find = |path| found(&matcher, &call("GET", path)).unwrap();

    assert_eq!(find("/v1/orders/latest"), "d-latest");
    assert_eq!(find("/v1/orders/42"), "c-by-id");
    assert_eq!(find("/v1/coupons"), "b-any-of-v1");
    assert_eq!(find("/health"), "a-all");
    assert_eq!(found(&matcher, &call("POST", "/v1/orders/42")), None);
}

#[test]
fn a_host_limits_an_endpoint_and_makes_it_more_specific() {
    let matcher = matcher(&[
        ("a-anywhere", plain("GET", "/v1/orders")),
        (
            "b-here",
            endpoint(
                "get",
                Some("API.cornermarket.example"),
                "/v1/orders",
                Match::Path,
            ),
        ),
    ]);
    let mut elsewhere = call("GET", "/v1/orders");
    elsewhere.host = "staging.cornermarket.example";

    assert_eq!(
        found(&matcher, &call("GET", "/v1/orders")).unwrap(),
        "b-here"
    );
    assert_eq!(found(&matcher, &elsewhere).unwrap(), "a-anywhere");
}

#[test]
fn query_parameters_have_to_be_there_and_others_do_not_count() {
    let params = BTreeMap::from([
        ("page".to_owned(), "2".to_owned()),
        ("q".to_owned(), "green tea".to_owned()),
    ]);
    let matcher = matcher(&[
        ("a-any", plain("GET", "/v1/products")),
        (
            "b-page-2",
            endpoint("GET", None, "/v1/products", Match::Query { params }),
        ),
    ]);
    let find = |path| found(&matcher, &call("GET", path)).unwrap();

    assert_eq!(
        find("/v1/products?sort=name&q=green+tea&page=2"),
        "b-page-2"
    );
    assert_eq!(find("/v1/products?page=2&q=green%20tea"), "b-page-2");
    assert_eq!(find("/v1/products?page=2"), "a-any");
    assert_eq!(find("/v1/products"), "a-any");
}

#[test]
fn a_body_field_or_a_graphql_operation_tells_endpoints_apart() {
    let by_field = Match::Body {
        field: "order.method".to_owned(),
        value: "card".to_owned(),
    };
    let by_operation = Match::Graphql {
        operation: "SearchStores".to_owned(),
    };
    let matcher = matcher(&[
        ("a-card", endpoint("POST", None, "/v1/payments", by_field)),
        ("b-payment", plain("POST", "/v1/payments")),
        ("c-stores", endpoint("POST", None, "/graphql", by_operation)),
    ]);
    let with = |path, body| {
        let mut call = call("POST", path);
        call.body = body;
        found(&matcher, &call)
    };
    let host = "api.cornermarket.example";

    assert!(matcher.needs_body("POST", host, "/v1/payments"));
    assert!(matcher.needs_body("POST", host, "/graphql"));
    assert!(!matcher.needs_body("GET", host, "/v1/payments"));
    assert_eq!(
        with("/v1/payments", r#"{"order": {"method": "card"}}"#).unwrap(),
        "a-card"
    );
    assert_eq!(
        with("/v1/payments", r#"{"order": {"method": "pix"}}"#).unwrap(),
        "b-payment"
    );
    assert_eq!(
        with("/graphql", r#"{"operationName": "SearchStores"}"#).unwrap(),
        "c-stores"
    );
    assert_eq!(with("/graphql", r#"{"operationName": "Other"}"#), None);
}
