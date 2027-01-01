//! Changes made to a project from the screens that edit it.

use crate::{
    next::{Answer, Unusable, free_id},
    project::{
        Chance, Choice, Endpoint, Failure, Match, Mock, MockBody, Project, Respond, SequenceEnd,
        Step, Stops, VERSION,
    },
    recordings::Recording,
};

/// What a response is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// Text, as typed in the editor.
    Json,
    /// A file of the `files` folder of the project, sent as `content_type`.
    File { file: String, content_type: String },
    /// No response at all.
    Failure(Failure),
}

impl Project {
    /// Changes which calls an endpoint is for, and where it stops them. Its id stays.
    pub fn set_request(
        &mut self,
        endpoint: &str,
        method: &str,
        path: &str,
        matching: Match,
        breakpoint: Stops,
    ) -> Result<(), Unusable> {
        let endpoint = self.endpoint_mut(endpoint)?;
        method.clone_into(&mut endpoint.method);
        path.trim().clone_into(&mut endpoint.path);
        endpoint.matching = matching;
        endpoint.breakpoint = breakpoint;
        Ok(())
    }

    /// Adds an endpoint that the server may not have, which `response` answers. Returns the
    /// ids of both.
    pub fn new_endpoint(
        &mut self,
        method: &str,
        path: &str,
        response: Mock,
    ) -> Result<(String, String), Unusable> {
        let path = path.split(['?', '#']).next().unwrap_or_default().trim();
        if !path.starts_with('/') {
            return Err(Unusable::Address);
        }
        let taken = self.endpoints.values().any(|endpoint| {
            endpoint.method.eq_ignore_ascii_case(method)
                && endpoint.path == path
                && endpoint.matching == Match::Path
        });
        if taken {
            return Err(Unusable::Exists);
        }
        let id = self.new_endpoint_id(method, path);
        let endpoint = Endpoint {
            version: VERSION,
            method: method.to_owned(),
            host: None,
            path: path.to_owned(),
            matching: Match::Path,
            respond: Respond::default(),
            breakpoint: Stops::default(),
            mocks: Vec::new(),
        };
        self.endpoints.insert(id.clone(), endpoint);
        let mock = self.add_response(&id, response)?;
        self.set_answer(&id, &Answer::Mock(mock.clone()))?;
        Ok((id, mock))
    }

    /// Adds a response to an endpoint, under an id made of its name. What answers stays.
    pub fn add_response(&mut self, endpoint: &str, response: Mock) -> Result<String, Unusable> {
        let endpoint = self.endpoint_mut(endpoint)?;
        let id = free_id(endpoint, &response.name);
        endpoint.mocks.push(Mock {
            id: id.clone(),
            ..response
        });
        Ok(id)
    }

    /// Makes a response to edit out of a recording, whose secrets are already hidden.
    pub fn mock_from(
        &mut self,
        endpoint: &str,
        recording: &Recording,
        name: &str,
    ) -> Result<String, Unusable> {
        self.add_response(
            endpoint,
            Mock {
                id: String::new(),
                name: name.to_owned(),
                status: Some(recording.status),
                delay_ms: 0,
                headers: recording.headers.clone(),
                body: recording.body.clone().map(|text| MockBody::Text { text }),
                failure: None,
            },
        )
    }

    /// Removes an endpoint, and what the scenarios say of it.
    pub fn remove_endpoint(&mut self, endpoint: &str) -> Result<(), Unusable> {
        self.endpoints.remove(endpoint).ok_or(Unusable::Gone)?;
        for scenario in &mut self.scenarios {
            scenario.choices.remove(endpoint);
        }
        Ok(())
    }

    /// Removes a response. What answered with it alone has no mock any more, and a scenario
    /// that chose it leaves the endpoint to the server.
    pub fn remove_mock(&mut self, endpoint: &str, mock: &str) -> Result<(), Unusable> {
        let item = self.endpoint_mut(endpoint)?;
        item.mock(mock).ok_or(Unusable::Gone)?;
        item.mocks.retain(|kept| kept.id != mock);

        let delay_ms = item.respond.delay_ms();
        let left_empty = match &mut item.respond {
            Respond::Fixed { answer, .. } => answer == mock,
            Respond::Sequence { steps, .. } => {
                steps.retain(|step| step.answer != mock);
                steps.is_empty()
            }
            Respond::Random { choices, .. } => {
                choices.retain(|chance| chance.answer != mock);
                choices.is_empty()
            }
            Respond::None { .. } | Respond::Real { .. } => false,
        };
        if left_empty {
            item.respond = Respond::None { delay_ms };
        }

        let chosen = Choice::Mock(mock.to_owned());
        for scenario in &mut self.scenarios {
            if scenario.choices.get(endpoint) == Some(&chosen) {
                scenario.choices.remove(endpoint);
            }
        }
        Ok(())
    }

    /// Who answers the calls to an endpoint. Its delay stays.
    pub fn set_answer(&mut self, endpoint: &str, answer: &Answer) -> Result<(), Unusable> {
        self.endpoint_mut(endpoint)?.answer_with(answer)
    }

    /// Makes an endpoint answer one step after the other. Its delay stays.
    pub fn set_sequence(
        &mut self,
        endpoint: &str,
        steps: Vec<Step>,
        end: SequenceEnd,
    ) -> Result<(), Unusable> {
        let endpoint = self.endpoint_mut(endpoint)?;
        let delay_ms = endpoint.respond.delay_ms();
        endpoint.respond = Respond::Sequence {
            steps,
            end,
            delay_ms,
        };
        Ok(())
    }

    /// Makes an endpoint answer a percentage of the calls with each response, and the rest
    /// with the server. Its delay stays.
    pub fn set_random(&mut self, endpoint: &str, choices: Vec<Chance>) -> Result<(), Unusable> {
        let endpoint = self.endpoint_mut(endpoint)?;
        let delay_ms = endpoint.respond.delay_ms();
        endpoint.respond = Respond::Random { choices, delay_ms };
        Ok(())
    }

    /// Changes what a response is made of. Its name and delay stay.
    pub fn set_content(
        &mut self,
        endpoint: &str,
        mock: &str,
        content: Content,
    ) -> Result<(), Unusable> {
        let endpoint = self.endpoint_mut(endpoint)?;
        let mock = endpoint.mocks.iter_mut().find(|item| item.id == mock);
        let mock = mock.ok_or(Unusable::Gone)?;
        match content {
            Content::Json => {
                if !matches!(mock.body, Some(MockBody::Text { .. })) {
                    mock.body = Some(MockBody::Text {
                        text: "{}".to_owned(),
                    });
                    set_content_type(mock, "application/json");
                }
                mock.failure = None;
                mock.status.get_or_insert(200);
            }
            Content::File { file, content_type } => {
                mock.body = Some(MockBody::File { file });
                set_content_type(mock, &content_type);
                mock.failure = None;
                mock.status.get_or_insert(200);
            }
            Content::Failure(failure) => {
                mock.failure = Some(failure);
                mock.status = None;
                mock.body = None;
                mock.headers = Vec::new();
            }
        }
        Ok(())
    }

    fn endpoint_mut(&mut self, id: &str) -> Result<&mut Endpoint, Unusable> {
        self.endpoints.get_mut(id).ok_or(Unusable::Gone)
    }
}

fn set_content_type(mock: &mut Mock, content_type: &str) {
    mock.headers
        .retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
    mock.headers
        .push(("content-type".to_owned(), content_type.to_owned()));
}
