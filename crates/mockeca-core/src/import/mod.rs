//! Endpoints read from what other tools write. Every secret is hidden as it is read, before it
//! is shown or saved (SPEC section 9).

mod curl;
mod har;

use hudsucker::hyper::Uri;

use crate::{
    mask::Mask,
    next::{Answer, Unusable},
    project::{Endpoint, Match, Mock, Project, Respond, Stops, VERSION},
};

/// The most responses taken for one endpoint, as many as the recordings that are kept.
pub const RESPONSE_LIMIT: usize = 20;

/// What is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A file of recorded HTTP sessions.
    Har,
    /// A `curl` command.
    Curl,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    #[error("this is not a HAR file")]
    NotHar,
    #[error("this is not a cURL command")]
    NotCurl,
    #[error("no request with an HTTP address was found")]
    Nothing,
}

/// An endpoint that the import would add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub method: String,
    pub host: String,
    /// Without the query.
    pub path: String,
    /// What it can answer with. Their ids are given when they are added.
    pub responses: Vec<Mock>,
    /// How many headers the request of a command has, and whether it has a body.
    pub headers: usize,
    pub has_body: bool,
}

/// What was read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub items: Vec<Item>,
    pub requests: usize,
    /// Secrets hidden in the responses, or left out with the request.
    pub tokens: usize,
    pub cookies: usize,
    /// Responses that are not taken: not text, or more than an endpoint takes.
    pub skipped: usize,
}

impl Found {
    /// Counts a secret by the name it goes by.
    fn secret(&mut self, name: &str) {
        if name.eq_ignore_ascii_case("cookie") || name.eq_ignore_ascii_case("set-cookie") {
            self.cookies += 1;
        } else {
            self.tokens += 1;
        }
    }

    /// The item of a method, host and path, made when there is none.
    fn item(&mut self, method: &str, host: &str, path: &str) -> &mut Item {
        let place = self
            .items
            .iter()
            .position(|item| item.method == method && item.host == host && item.path == path);
        let place = place.unwrap_or_else(|| {
            self.items.push(Item {
                method: method.to_owned(),
                host: host.to_owned(),
                path: path.to_owned(),
                responses: Vec::new(),
                headers: 0,
                has_body: false,
            });
            self.items.len() - 1
        });
        &mut self.items[place]
    }
}

/// The method, host and path of an address of HTTP.
fn address(url: &str) -> Option<(String, String)> {
    let uri: Uri = url.parse().ok()?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) {
        return None;
    }
    let host = uri.host()?.to_ascii_lowercase();
    Some((host, uri.path().to_owned()))
}

pub fn read(source: Source, text: &str, mask: &Mask) -> Result<Found, ImportError> {
    let found = match source {
        Source::Har => har::read(text, mask)?,
        Source::Curl => curl::read(text, mask)?,
    };
    if found.items.is_empty() {
        return Err(ImportError::Nothing);
    }
    Ok(found)
}

/// What to do with an item whose endpoint the project already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Its responses are added to those there are.
    Merge,
    /// Its responses take the place of those there are.
    Replace,
    /// Another endpoint is made.
    Another,
}

impl Project {
    /// The endpoint that an item is of: the same method and path, on its host or on any.
    pub fn endpoint_of(&self, item: &Item) -> Option<&str> {
        self.endpoints
            .iter()
            .find(|(_, endpoint)| {
                endpoint.method.eq_ignore_ascii_case(&item.method)
                    && endpoint.path == item.path
                    && endpoint.matching == Match::Path
                    && endpoint
                        .host
                        .as_deref()
                        .is_none_or(|host| host.eq_ignore_ascii_case(&item.host))
            })
            .map(|(id, _)| id.as_str())
    }

    /// Adds an item, and starts reading its host when the project says nothing of it. Returns
    /// the id of the endpoint.
    pub fn import(&mut self, item: &Item, way: Way) -> Result<String, Unusable> {
        let there = self.endpoint_of(item).map(ToOwned::to_owned);
        let id = match (there, way) {
            (Some(id), Way::Merge) => {
                self.merge(&id, &item.responses)?;
                id
            }
            (Some(id), Way::Replace) => {
                let old: Vec<String> = self.endpoints[&id]
                    .mocks
                    .iter()
                    .map(|mock| mock.id.clone())
                    .collect();
                for mock in old {
                    self.remove_mock(&id, &mock)?;
                }
                self.merge(&id, &item.responses)?;
                self.answer_with_the_best(&id)?;
                id
            }
            (None, _) | (Some(_), Way::Another) => self.add_item(item)?,
        };
        self.read_host(Some(&item.host));
        Ok(id)
    }

    fn add_item(&mut self, item: &Item) -> Result<String, Unusable> {
        let id = self.new_endpoint_id(&item.method, &item.path);
        let endpoint = Endpoint {
            version: VERSION,
            method: item.method.clone(),
            host: Some(item.host.clone()),
            path: item.path.clone(),
            matching: Match::Path,
            respond: Respond::default(),
            breakpoint: Stops::default(),
            mocks: Vec::new(),
        };
        self.endpoints.insert(id.clone(), endpoint);
        self.merge(&id, &item.responses)?;
        self.answer_with_the_best(&id)?;
        Ok(id)
    }

    /// Adds the responses the endpoint does not have yet.
    fn merge(&mut self, id: &str, responses: &[Mock]) -> Result<(), Unusable> {
        for response in responses {
            let endpoint = self.endpoints.get(id).ok_or(Unusable::Gone)?;
            let there = endpoint
                .mocks
                .iter()
                .any(|mock| mock.status == response.status && mock.body == response.body);
            if !there {
                self.add_response(id, response.clone())?;
            }
        }
        Ok(())
    }

    /// The first response that is not an error answers, or else the first.
    fn answer_with_the_best(&mut self, id: &str) -> Result<(), Unusable> {
        let mocks = &self.endpoints.get(id).ok_or(Unusable::Gone)?.mocks;
        let best = mocks
            .iter()
            .find(|mock| mock.status.unwrap_or(200) < 400)
            .or_else(|| mocks.first())
            .map(|mock| mock.id.clone());
        match best {
            Some(mock) => self.set_answer(id, &Answer::Mock(mock)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        hosts::HostAction,
        project::{Host, MockBody},
    };

    fn item(responses: &[(u16, &str)]) -> Item {
        let responses = responses
            .iter()
            .map(|(status, body)| Mock {
                id: String::new(),
                name: status.to_string(),
                status: Some(*status),
                delay_ms: 0,
                headers: Vec::new(),
                body: Some(MockBody::Text {
                    text: (*body).to_owned(),
                }),
                failure: None,
            })
            .collect();
        Item {
            method: "GET".to_owned(),
            host: "api.example.com".to_owned(),
            path: "/v1/orders".to_owned(),
            responses,
            headers: 0,
            has_body: false,
        }
    }

    fn answers(project: &Project, id: &str) -> Vec<String> {
        let answers = project.endpoints[id].respond.answers();
        answers.into_iter().map(ToOwned::to_owned).collect()
    }

    #[test]
    fn a_new_endpoint_answers_with_its_first_good_response_and_its_host_is_read() {
        let mut project = Project::default();

        let id = project
            .import(&item(&[(500, "a"), (200, "b"), (200, "b")]), Way::Merge)
            .unwrap();

        assert_eq!(id, "get-v1-orders");
        assert_eq!(project.endpoints[&id].mocks.len(), 2);
        assert_eq!(answers(&project, &id), ["200"]);
        assert_eq!(project.settings.hosts[0].pattern, "api.example.com");
        assert_eq!(project.settings.hosts[0].action, HostAction::Read);
    }

    #[test]
    fn merging_keeps_what_answers_and_replacing_does_not() {
        let mut project = Project::default();
        let id = project.import(&item(&[(200, "a")]), Way::Merge).unwrap();

        let merged = project
            .import(&item(&[(200, "a"), (201, "c")]), Way::Merge)
            .unwrap();

        assert_eq!(merged, id);
        assert_eq!(project.endpoints[&id].mocks.len(), 2);
        assert_eq!(answers(&project, &id), ["200"]);

        project.import(&item(&[(404, "d")]), Way::Replace).unwrap();

        assert_eq!(project.endpoints[&id].mocks.len(), 1);
        assert_eq!(answers(&project, &id), ["404"]);
        assert_eq!(project.settings.hosts.len(), 1);
    }

    #[test]
    fn another_endpoint_can_be_made_and_a_listed_host_is_left_as_it_is() {
        let mut project = Project::default();
        project.settings.hosts.push(Host {
            pattern: "api.example.com".to_owned(),
            action: HostAction::PassThrough,
        });
        project.import(&item(&[(200, "a")]), Way::Merge).unwrap();

        let other = project.import(&item(&[(200, "b")]), Way::Another).unwrap();

        assert_eq!(other, "get-v1-orders-2");
        assert_eq!(project.settings.hosts.len(), 1);
        assert_eq!(project.settings.hosts[0].action, HostAction::PassThrough);
    }
}
