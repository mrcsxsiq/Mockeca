//! Changes made to a project from the screens that edit it.

use crate::{
    next::{Answer, Unusable, free_id},
    project::{
        Action, Chance, Choice, Condition, Endpoint, Failure, Field, Join, Match, Mock, MockBody,
        Op, Project, Respond, Rule, RuleSet, Scenario, SequenceEnd, Step, Stops, Unmatched,
        VERSION,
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

    /// Adds a rule after the others and returns its id. It starts off, so that nothing changes
    /// before the user has said what it is for.
    pub fn new_rule(&mut self, name: &str) -> String {
        let mut number = 1;
        let id = loop {
            let id = format!("rule-{number}");
            if self.rules.iter().all(|rule| rule.id != id) {
                break id;
            }
            number += 1;
        };
        self.rules.push(Rule {
            id: id.clone(),
            name: name.to_owned(),
            enabled: false,
            method: None,
            path: "*".to_owned(),
            conditions: vec![Condition {
                join: Join::And,
                field: Field::Status,
                name: None,
                op: Op::Is,
                value: "200".to_owned(),
            }],
            actions: vec![Action::SetStatus { status: 500 }],
        });
        id
    }

    /// Changes the rule with the id of `changed`. Its place stays.
    pub fn set_rule(&mut self, changed: Rule) -> Result<(), Unusable> {
        let place = self.rule_place(&changed.id)?;
        self.rules[place] = changed;
        Ok(())
    }

    /// Moves a rule so that `to` of the others come before it: the first that matches wins.
    pub fn move_rule(&mut self, id: &str, to: usize) -> Result<(), Unusable> {
        let place = self.rule_place(id)?;
        let rule = self.rules.remove(place);
        self.rules.insert(to.min(self.rules.len()), rule);
        Ok(())
    }

    /// Removes a rule that no scenario names.
    pub fn remove_rule(&mut self, id: &str) -> Result<(), Unusable> {
        let place = self.rule_place(id)?;
        let only = RuleSet::Only(id.to_owned());
        if let Some(scenario) = self.scenarios.iter().find(|known| known.rules == only) {
            return Err(Unusable::InScenario(scenario.name.clone()));
        }
        self.rules.remove(place);
        Ok(())
    }

    fn rule_place(&self, id: &str) -> Result<usize, Unusable> {
        let place = self.rules.iter().position(|rule| rule.id == id);
        place.ok_or(Unusable::Gone)
    }

    /// Adds a scenario that leaves every endpoint to the server. Returns its name, which is
    /// `name` or else one made of it that no other has.
    pub fn new_scenario(&mut self, name: &str) -> String {
        let name = self.free_name(name);
        self.scenarios.push(Scenario {
            name: name.clone(),
            choices: Default::default(),
            unmatched: Unmatched::default(),
            rules: RuleSet::default(),
        });
        name
    }

    /// Puts a copy of a scenario after it, under `name` or else one made of it.
    pub fn duplicate_scenario(&mut self, of: &str, name: &str) -> Result<String, Unusable> {
        let place = self.scenario_place(of)?;
        let mut copy = self.scenarios[place].clone();
        copy.name = self.free_name(name);
        let name = copy.name.clone();
        self.scenarios.insert(place + 1, copy);
        Ok(name)
    }

    /// Changes the scenario called `name`, its name too.
    pub fn set_scenario(&mut self, name: &str, mut changed: Scenario) -> Result<(), Unusable> {
        let place = self.scenario_place(name)?;
        changed.name = changed.name.trim().to_owned();
        if changed.name.is_empty() {
            return Err(Unusable::NoName);
        }
        let mut others = self.scenarios.iter().enumerate();
        if others.any(|(index, known)| index != place && known.name == changed.name) {
            return Err(Unusable::Named(changed.name));
        }
        // An endpoint left alone means the server, and is not written.
        changed.choices.retain(|_, choice| *choice != Choice::Real);
        self.scenarios[place] = changed;
        Ok(())
    }

    pub fn remove_scenario(&mut self, name: &str) -> Result<(), Unusable> {
        let place = self.scenario_place(name)?;
        self.scenarios.remove(place);
        Ok(())
    }

    fn scenario_place(&self, name: &str) -> Result<usize, Unusable> {
        let mut scenarios = self.scenarios.iter();
        let place = scenarios.position(|scenario| scenario.name == name);
        place.ok_or(Unusable::Gone)
    }

    /// `name`, or `name` with the first number after it that makes it one no scenario has.
    fn free_name(&self, name: &str) -> String {
        let taken = |name: &str| self.scenarios.iter().any(|known| known.name == name);
        let mut free = name.to_owned();
        let mut number = 2;
        while taken(&free) {
            free = format!("{name} {number}");
            number += 1;
        }
        free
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
