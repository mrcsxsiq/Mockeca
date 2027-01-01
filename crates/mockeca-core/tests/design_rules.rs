//! The engine says about the sample requests of the design what the design says. The fixture is
//! written by running the code of `design/prototype/Rules.dc.html` on its own samples.

use mockeca_core::{
    facts::Facts,
    project::Rule,
    rules::{self, Rules, Seen},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    rules: Vec<Rule>,
    samples: Vec<Sample>,
    /// For each sample, what the design says about each rule.
    verdicts: Vec<Vec<Verdict>>,
}

#[derive(Deserialize)]
struct Sample {
    name: String,
    method: String,
    path: String,
    status: u16,
    call: u32,
    headers: std::collections::BTreeMap<String, String>,
    query: String,
    request: String,
    body: String,
}

#[derive(Deserialize)]
struct Verdict {
    /// Why it does not match, or empty.
    why: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    body: String,
}

#[test]
fn the_rules_of_the_design_give_the_same_verdicts() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("fixtures/design-rules.json")).unwrap();
    let mut matches = 0;

    for (sample, verdicts) in fixture.samples.iter().zip(&fixture.verdicts) {
        let mut facts = Facts {
            method: sample.method.clone(),
            path: sample.path.clone(),
            query: sample.query.clone(),
            body: sample.request.clone(),
            call: sample.call,
            ..Facts::default()
        };
        for (name, value) in &sample.headers {
            let name: hyper::header::HeaderName = name.parse().unwrap();
            facts.headers.insert(name, value.parse().unwrap());
        }
        let seen = Seen {
            status: sample.status,
            body: Some(&sample.body),
        };

        for (rule, verdict) in fixture.rules.iter().zip(verdicts) {
            let context = format!("{} / {}", sample.name, rule.name);
            let why = Rules::why_not(rule, &facts, seen).err();
            let why = why.map(|reason| reason.to_string()).unwrap_or_default();
            assert_eq!(why, verdict.why, "{context}");
            if !why.is_empty() {
                continue;
            }

            let outcome = rules::run(rule, sample.status, Some(&sample.body));
            let mut status = outcome.status.unwrap_or(sample.status).to_string();
            if outcome.wait_ms > 0 {
                status = format!("{status} after {} s", outcome.wait_ms / 1000);
            }
            assert_eq!(status, verdict.status, "{context}");
            let body = outcome.body.as_deref().unwrap_or(&sample.body);
            assert_eq!(body, verdict.body, "{context}");
            matches += 1;
        }
    }
    assert!(matches >= 10, "{matches}");
}
