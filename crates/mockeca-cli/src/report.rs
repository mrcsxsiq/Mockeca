//! What `mockeca run` tells at the end: the requests that had no mock, the ones a breakpoint
//! stopped and the mocks that nothing used. A report is often kept by a CI, so a query string,
//! where tokens often travel, is never written.

use std::collections::{BTreeMap, HashMap, HashSet};

use mockeca_core::{
    proxy::{Event, Step, Unused},
    session::Source,
};
use serde::Serialize;

#[derive(Default)]
pub struct Report {
    /// Method and address of the requests under way, by id.
    under_way: HashMap<u64, (String, String)>,
    /// Those already counted as having no mock.
    counted: HashSet<u64>,
    no_mock: BTreeMap<(String, String), u32>,
    stopped: BTreeMap<(String, String), u32>,
}

impl Report {
    /// Takes note of `event`.
    pub fn see(&mut self, event: &Event) {
        match event {
            Event::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                via: _,
                from: _,
                at: _,
            } => {
                let port = port.map_or_else(String::new, |port| format!(":{port}"));
                let path = target.split('?').next().unwrap_or_default();
                let url = format!("{scheme}://{host}{port}{path}");
                self.under_way.insert(*id, (method.clone(), url));
            }
            // No endpoint, or one with no mock that the policy then answers for.
            Event::Log {
                id,
                step: Step::Endpoint(None) | Step::Choice(Some(Source::Unmatched)),
                after: _,
            } => {
                if let Some(request) = self.under_way.get(id)
                    && self.counted.insert(*id)
                {
                    *self.no_mock.entry(request.clone()).or_default() += 1;
                }
            }
            Event::Held { id, .. } => {
                if let Some(request) = self.under_way.get(id) {
                    *self.stopped.entry(request.clone()).or_default() += 1;
                }
            }
            Event::Response { id, .. }
            | Event::Answered { id, .. }
            | Event::Dropped { id, .. }
            | Event::Failed { id, .. }
            | Event::GaveUp { id } => {
                self.under_way.remove(id);
                self.counted.remove(id);
            }
            _ => {}
        }
    }

    /// The report as JSON.
    pub fn json(&self, unused: &[Unused]) -> String {
        let requests = |counts: &BTreeMap<(String, String), u32>| {
            counts
                .iter()
                .map(|((method, url), calls)| Requests {
                    method: method.clone(),
                    url: url.clone(),
                    calls: *calls,
                })
                .collect()
        };
        let written = Written {
            no_mock: requests(&self.no_mock),
            stopped_at_breakpoint: requests(&self.stopped),
            unused_mocks: unused
                .iter()
                .map(|unused| UnusedMock {
                    endpoint: unused.endpoint.clone(),
                    method: unused.method.clone(),
                    path: unused.path.clone(),
                    mock: unused.mock.clone(),
                    name: unused.name.clone(),
                })
                .collect(),
        };
        let mut json = serde_json::to_string_pretty(&written).expect("text and numbers");
        json.push('\n');
        json
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    no_mock: Vec<Requests>,
    stopped_at_breakpoint: Vec<Requests>,
    unused_mocks: Vec<UnusedMock>,
}

#[derive(Serialize)]
struct Requests {
    method: String,
    url: String,
    calls: u32,
}

#[derive(Serialize)]
struct UnusedMock {
    endpoint: String,
    method: String,
    path: String,
    mock: String,
    name: String,
}
