//! What happens to one request, in the order of SPEC section 3.

use std::{
    error::Error,
    net::IpAddr,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant, SystemTime},
};

use http_body_util::{BodyExt, Full, StreamBody, combinators::BoxBody};
use hudsucker::{
    Body, HttpContext, HttpHandler, RequestOrResponse,
    futures::stream,
    hyper::{
        Method, Request, Response, StatusCode, Uri, Version,
        body::{Body as _, Bytes, Frame},
        header::{
            ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderName,
            HeaderValue, TRANSFER_ENCODING, USER_AGENT,
        },
        upgrade,
    },
    hyper_util::{
        client::legacy::{self, connect::HttpInfo},
        rt::TokioIo,
    },
};
use tokio::io::copy_bidirectional;

use super::{
    By, Changes, Decision, DeviceId, DeviceSettings, Event, NetworkProfile, Origin, Shared, Side,
    Step,
    connector::Link,
    gate::{Asked, gate},
    live::{self, Opening},
    measured::Measured,
    paced::Paced,
    refusals,
};
use crate::{
    capture::{Answer, Kept, Message, Record},
    dynamic, encoding,
    facts::Facts,
    hosts::HostAction,
    matching::Call,
    mock,
    project::{Action, Failure, Mock, RuleSet, Unmatched},
    rules::{self, Seen},
    session::{InForce, Reply, Source},
};

/// What the "server error" choice of a scenario answers, with the status 500.
const SERVER_ERROR: &str = r#"{"error":"server_error","message":"Simulated server error."}"#;

/// What is left to do with a request once something answers it.
#[derive(Clone)]
struct Exchange {
    id: u64,
    /// When the request arrived.
    started: Instant,
    /// The delay before the app gets the answer, of the endpoint and of the mock.
    delay_ms: u64,
    stop_response: Option<Origin>,
    /// What the popup of the request said of stopping at the answer.
    asked_stop: Option<bool>,
    facts: Facts,
    rules: Ruling,
    /// A rule asks for the connection to be dropped instead of delivering.
    drop_by: Option<By>,
    /// The network of the device that asked.
    network: NetworkProfile,
    device: DeviceId,
}

impl Exchange {
    /// How long the app waits for the answer: the delay chosen for it, and that of its network.
    fn wait_ms(&self) -> u64 {
        self.delay_ms.saturating_add(self.network.delay_ms())
    }
}

/// What the rules may do to one request.
#[derive(Clone)]
struct Ruling {
    set: RuleSet,
    /// Off with the mocks: only their breakpoints count then.
    changes: bool,
    breakpoints: bool,
    /// The rule that stopped the request, by id.
    stopped: Option<String>,
}

/// `hudsucker` clones it for each request, so `current` pairs a response with its request.
#[derive(Clone)]
pub struct Handler {
    shared: Arc<Shared>,
    /// The port of the proxy whose requests these are.
    via: u16,
    current: Option<Exchange>,
}

impl Handler {
    pub fn new(shared: Arc<Shared>, via: u16) -> Self {
        Self {
            shared,
            via,
            current: None,
        }
    }

    /// What the device behind a connection has of its own.
    fn settings_of(&self, ctx: &HttpContext) -> DeviceSettings {
        let device = self.shared.device_id(ctx.client_addr.ip(), self.via);
        self.shared.profiles().settings(device)
    }

    /// A request to a host that is read.
    async fn read(
        &mut self,
        req: Request<Body>,
        host: String,
        device: IpAddr,
    ) -> RequestOrResponse {
        let shared = self.shared.clone();
        let sender = shared.device_id(device, self.via);
        let settings = shared.profiles().settings(sender);
        let network = settings.network;
        let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
        let method = req.method().clone();
        let uri = req.uri().clone();
        let path = uri.path();
        let started = Instant::now();
        // Remembered before the app hears of it, so that it can ask for it right away.
        let record = Record::new(
            method.clone(),
            uri.to_string(),
            req.headers().clone(),
            started,
        );
        shared.captures().insert(id, record);
        let from = shared.is_device(device).then(|| device.to_canonical());
        shared.send(request_event(
            id,
            &method,
            &uri,
            host.clone(),
            self.via,
            from,
        ));
        shared.log(id, Step::Host);
        // A request lost on the network reaches nothing.
        let lost = shared.profiles().lose(sender);
        if lost {
            let by = By::Network(network);
            return self.close(id, network.delay_ms(), by).await.into();
        }
        let req = self.copied(id, req);

        let breakpoints = shared.breakpoints_active();
        let mocks = shared.mocks_active();
        let active = shared.active().clone();
        let in_force = InForce {
            device: settings.scenario.as_deref(),
            active: active.as_deref(),
        };
        // The body is taken in only when choosing the endpoint, a rule, or what may be typed at
        // a popup needs it. With the mocks off, the scenario is skipped too, and rules are only
        // there to stop.
        let (set, needs_body) = {
            let session = shared.session();
            let set = if mocks {
                session.rule_set(in_force)
            } else {
                RuleSet::Project
            };
            let for_rules = (mocks || breakpoints)
                && session
                    .rules()
                    .need_request_body(&set, method.as_str(), path);
            let may_stop = breakpoints && session.rules().may_stop(&set, method.as_str(), path);
            let needs = for_rules || may_stop || session.needs_body(method.as_str(), &host, path);
            (set, needs)
        };
        let headers = req.headers().clone();
        let (mut req, body) = if needs_body {
            match buffered(req).await {
                Ok(read) => read,
                Err(reason) => {
                    shared.send(Event::Failed { id, reason });
                    return not_received();
                }
            }
        } else {
            (req, String::new())
        };

        // 2. The endpoint, and which call of it this is.
        let query = uri.query().unwrap_or_default();
        let (found, endpoint, call) = {
            let mut session = shared.session();
            let found = session.find(&Call {
                method: method.as_str(),
                host: &host,
                path,
                query,
                body: &body,
            });
            let endpoint = found
                .as_ref()
                .and_then(|found| session.endpoint(&found.id))
                .cloned();
            let call = match &found {
                Some(found) => session.count(&found.id),
                None => session.count(&format!("{method} {host}{path}")),
            };
            (found, endpoint, call)
        };
        let endpoint_id = found.as_ref().map(|found| found.id.clone());
        shared.captures().change(id, |record| record.call = call);
        shared.log(id, Step::Endpoint(endpoint_id.clone()));
        let mut exchange = Exchange {
            id,
            started,
            delay_ms: 0,
            stop_response: None,
            asked_stop: None,
            drop_by: None,
            network,
            device: sender,
            rules: Ruling {
                set,
                changes: mocks,
                breakpoints,
                stopped: None,
            },
            facts: Facts {
                method: method.to_string(),
                path: path.to_owned(),
                headers,
                query: query.to_owned(),
                params: found.map(|found| found.params).unwrap_or_default(),
                body,
                call,
            },
        };

        // A response picked for this call at the popup of one the app gave up on: it is not
        // asked about again.
        if let Some(mock) = shared.one_shot(&method, &host, path) {
            let req = match buffered(req).await {
                Ok((req, body)) => {
                    exchange.facts.body = body;
                    req
                }
                Err(reason) => {
                    shared.send(Event::Failed { id, reason });
                    return not_received();
                }
            };
            shared.log(id, Step::Choice(Some(Source::Popup)));
            drain(req).await;
            return self.chosen_at_popup(exchange, mock).await;
        }

        // 3. The request breakpoint. A rule that only looks at the request stops here too.
        let stops_here = endpoint
            .as_ref()
            .is_some_and(|endpoint| endpoint.breakpoint.request);
        if breakpoints {
            let session = shared.session();
            let rule = session
                .rules()
                .before_response(&exchange.rules.set, &exchange.facts);
            exchange.rules.stopped = rule
                .filter(|rule| rule.actions.contains(&Action::Breakpoint))
                .map(|rule| rule.id.clone());
        }
        let origin = if !breakpoints {
            None
        } else if shared.stops(&method, &host, path, Side::Request) {
            Some(Origin::App)
        } else if stops_here {
            Some(Origin::Project)
        } else {
            exchange.rules.stopped.is_some().then_some(Origin::Rule)
        };
        let stopped = origin.is_some();
        shared.log(id, Step::RequestBreakpoint(stopped));
        let mut taken = needs_body;
        if let Some(origin) = origin {
            // The popup shows the body, so it is all taken in before the request is held.
            if !taken {
                (req, exchange.facts.body) = match buffered(req).await {
                    Ok(read) => read,
                    Err(reason) => {
                        shared.send(Event::Failed { id, reason });
                        return not_received();
                    }
                };
                taken = true;
            }
            (exchange, req) = match self.at_request(exchange, req, origin).await {
                Ok(goes_on) => goes_on,
                Err(answer) => return *answer,
            };
        }

        // 4. Who answers. With the mocks off, the server, and no delay either.
        let chosen = mocks.then(|| {
            let mut session = shared.session();
            session.choose(endpoint_id.as_deref(), in_force)
        });
        let (reply, source) = match chosen {
            Some((reply, source)) => (reply, Some(source)),
            None => (Reply::Server, None),
        };
        if let Some(endpoint) = &endpoint {
            if source.is_some() {
                exchange.delay_ms = endpoint.respond.delay_ms();
            }
            let stops = breakpoints && endpoint.breakpoint.response;
            exchange.stop_response = stops.then_some(Origin::Project);
        }
        if breakpoints && shared.stops(&method, &host, path, Side::Response) {
            exchange.stop_response = Some(Origin::App);
        }
        // The body leaves with the request: it is taken in now for what may be typed when the
        // answer stops.
        if exchange.stop_response.is_some() && !taken {
            match buffered(req).await {
                Ok((rebuilt, body)) => {
                    req = rebuilt;
                    exchange.facts.body = body;
                }
                Err(reason) => {
                    shared.send(Event::Failed { id, reason });
                    return not_received();
                }
            }
        }
        // A choice that stops, of the policy or of a scenario. Nothing is asked twice: not
        // after the breakpoint of the request.
        let asks = match reply {
            Reply::Breakpoint => Some(Origin::Scenario),
            Reply::Unmatched(Unmatched::Breakpoint) => Some(Origin::Unmatched),
            _ => None,
        }
        .filter(|_| breakpoints && !stopped);
        let scenario = match &source {
            Some(Source::DeviceScenario(name) | Source::Scenario(name)) => name.clone(),
            _ => String::new(),
        };
        shared.log(id, Step::Choice(source));

        // 5. The response.
        if let Some(origin) = asks {
            if !taken && exchange.stop_response.is_none() {
                (req, exchange.facts.body) = match buffered(req).await {
                    Ok(read) => read,
                    Err(reason) => {
                        shared.send(Event::Failed { id, reason });
                        return not_received();
                    }
                };
            }
            return match self.at_request(exchange, req, origin).await {
                Ok((exchange, req)) => self.forward(exchange, req),
                Err(answer) => *answer,
            };
        }
        match reply {
            Reply::Mock(mock) => {
                exchange.delay_ms += mock.delay_ms;
                match buffered(req).await {
                    Ok((_, body)) => exchange.facts.body = body,
                    Err(reason) => {
                        shared.send(Event::Failed { id, reason });
                        return not_received();
                    }
                }
                self.mocked(exchange, *mock).await
            }
            Reply::Unmatched(Unmatched::Error { status }) => {
                drain(req).await;
                let response = mock::no_mock(status);
                self.finish(exchange, response, Some(By::NoMock))
                    .await
                    .into()
            }
            Reply::Unmatched(Unmatched::Drop) => {
                drain(req).await;
                self.close(id, exchange.wait_ms(), By::NoMock).await.into()
            }
            Reply::ServerError => {
                drain(req).await;
                let error = mock::json(500, SERVER_ERROR.to_owned());
                let response = mock::marked(error, &scenario);
                self.finish(exchange, response, Some(By::Scenario(scenario)))
                    .await
                    .into()
            }
            Reply::NoConnection => {
                drain(req).await;
                self.close(id, exchange.wait_ms(), By::Scenario(scenario))
                    .await
                    .into()
            }
            Reply::Server
            | Reply::Breakpoint
            | Reply::Unmatched(Unmatched::Pass | Unmatched::Breakpoint) => {
                self.forward(exchange, req)
            }
        }
    }

    async fn mocked(&self, exchange: Exchange, mock: Mock) -> RequestOrResponse {
        let by = By::Mock(mock.name.clone());
        self.shared
            .log(exchange.id, Step::Mocked(mock.name.clone()));
        match mock.failure {
            Some(Failure::NoConnection) => {
                self.close(exchange.id, exchange.wait_ms(), by).await.into()
            }
            Some(Failure::Timeout) => self.stall(exchange, by).await,
            None => {
                let folder = self.shared.folder().clone();
                match mock::response(&mock, folder.as_deref(), &exchange.facts).await {
                    Ok(response) => self.finish(exchange, response, Some(by)).await.into(),
                    Err(reason) => {
                        self.shared.send(Event::Failed {
                            id: exchange.id,
                            reason,
                        });
                        let text = "Mockeca could not read the file of the mock.\n";
                        plain(StatusCode::BAD_GATEWAY, text).into()
                    }
                }
            }
        }
    }

    /// Answers with what was typed at the popup.
    async fn typed(
        &self,
        mut exchange: Exchange,
        req: Request<Body>,
        status: u16,
        body: &str,
    ) -> RequestOrResponse {
        match buffered(req).await {
            Ok((_, read)) => exchange.facts.body = read,
            Err(reason) => {
                self.shared.send(Event::Failed {
                    id: exchange.id,
                    reason,
                });
                return not_received();
            }
        }
        let answer = given(status, body, &exchange.facts);
        self.deliver(exchange, answer, Some(By::Popup)).await.into()
    }

    /// Holds a request at its popup. `Ok` is what goes on, and `Err` what the app gets
    /// instead.
    async fn at_request(
        &mut self,
        mut exchange: Exchange,
        req: Request<Body>,
        origin: Origin,
    ) -> Result<(Exchange, Request<Body>), Box<RequestOrResponse>> {
        let id = exchange.id;
        let answer = match self.shared.hold(id, Side::Request, origin).await {
            Decision::Continue => return Ok((exchange, req)),
            Decision::Change(changes) => {
                exchange.asked_stop = changes.stop_response;
                let req = changed(&mut exchange.facts, req, &changes);
                self.went_as(id, req.headers(), &changes);
                return Ok((exchange, req));
            }
            Decision::Answer { status, body } => self.typed(exchange, req, status, &body).await,
            Decision::Mock(mock) => {
                drain(req).await;
                self.chosen_at_popup(exchange, *mock).await
            }
            Decision::Abort => {
                drain(req).await;
                self.close(id, 0, By::Popup).await.into()
            }
        };
        Err(Box::new(answer))
    }

    /// Keeps the headers and the body that go on, in the place of those that came. The method
    /// and the path stay as the app asked: they are what the next call is matched by.
    fn went_as(&self, id: u64, headers: &HeaderMap, changes: &Changes) {
        self.shared.captures().change(id, |record| {
            record.request.headers = headers.clone();
            if let Some(text) = &changes.body {
                record.request.body = Kept::whole(Bytes::from(text.clone()));
            }
        });
    }

    /// Answers with the mock chosen at the popup.
    async fn chosen_at_popup(&self, mut exchange: Exchange, mock: Mock) -> RequestOrResponse {
        let (mock, by) = picked(mock);
        self.shared
            .log(exchange.id, Step::Mocked(mock.name.clone()));
        exchange.delay_ms = mock.delay_ms;
        match mock.failure {
            Some(Failure::NoConnection) => {
                self.close(exchange.id, exchange.wait_ms(), by).await.into()
            }
            Some(Failure::Timeout) => self.stall(exchange, by).await,
            None => {
                let folder = self.shared.folder().clone();
                match mock::response(&mock, folder.as_deref(), &exchange.facts).await {
                    Ok(response) => self.deliver(exchange, response, Some(by)).await.into(),
                    Err(reason) => self.not_arrived(exchange.id, reason).into(),
                }
            }
        }
    }

    /// Never answers. The app closes the connection when it has waited enough, and `hyper`
    /// then drops this future.
    async fn stall(&self, exchange: Exchange, by: By) -> RequestOrResponse {
        self.stall_answer(exchange.id, by).await.into()
    }

    async fn stall_answer(&self, id: u64, by: By) -> Response<Body> {
        self.shared.send(Event::Stalled { id, by });
        let _waiting = Stalled {
            shared: &self.shared,
            id,
        };
        std::future::pending().await
    }

    /// Lets a request go that is not looked into. The tunnel of one would go straight to its
    /// server, so behind a company proxy it is opened here.
    async fn pass(&self, request: Request<Body>, host: &str) -> RequestOrResponse {
        let company = self.shared.company.to(host);
        let Some(company) = company.filter(|_| request.method() == Method::CONNECT) else {
            return request.into();
        };
        let port = request.uri().port_u16().unwrap_or(443);
        match company.tunnel(host, port).await {
            Ok(mut server) => {
                let app = upgrade::on(request);
                tokio::spawn(async move {
                    // Either side may hang up at any time: there is nothing to tell.
                    if let Ok(app) = app.await {
                        let _ = copy_bidirectional(&mut TokioIo::new(app), &mut server).await;
                    }
                });
                Response::new(Body::empty()).into()
            }
            Err(_) => {
                let text = "Mockeca could not reach the server through the company proxy.\n";
                plain(StatusCode::BAD_GATEWAY, text).into()
            }
        }
    }

    /// Opens the WebSocket here, so that the app gets the answer of the server and each
    /// message can be seen.
    async fn open_socket(&mut self, request: Request<Body>) -> RequestOrResponse {
        let Some(exchange) = self.current.take() else {
            return request.into();
        };
        let id = exchange.id;
        let device = exchange.device;
        self.shared.log(id, Step::Forwarded);
        let (response, relay) = match live::open(
            request,
            self.shared.upstream.clone(),
            self.shared.company.clone(),
        )
        .await
        {
            Ok(Opening::Open(response, relay)) => (response, Some(relay)),
            Ok(Opening::Refused(response)) => (response, None),
            Err(reason) => {
                self.shared.send(Event::Failed { id, reason });
                let text = "Mockeca could not reach the server.\n";
                return plain(StatusCode::BAD_GATEWAY, text).into();
            }
        };
        self.noted(id, &response);
        let status = response.status().as_u16();
        self.shared.log(id, Step::Received { status });
        let response = self.deliver(exchange, response, None).await;
        if let Some(relay) = relay {
            tokio::spawn(relay.run(self.shared.clone(), id, device));
        }
        response.into()
    }

    /// Lets the request go to the server; its answer comes to `handle_response`.
    fn forward(&mut self, exchange: Exchange, mut req: Request<Body>) -> RequestOrResponse {
        // A compressed stream of events could not be read as it passes.
        if live::asks_for_events(req.headers()) {
            req.headers_mut().remove(ACCEPT_ENCODING);
        }
        let now = Instant::now();
        self.shared
            .captures()
            .change(exchange.id, |record| record.marks.forwarded = Some(now));
        self.shared.log(exchange.id, Step::Forwarded);
        self.current = Some(exchange);
        req.into()
    }

    /// Closes the connection with no answer, after the delay.
    async fn close(&self, id: u64, delay_ms: u64, by: By) -> Response<Body> {
        wait(delay_ms).await;
        self.delivering(id, delay_ms);
        self.shared.send(Event::Dropped { id, by });
        self.shared.log(id, Step::Delivered { delay_ms });
        mock::dropped()
    }

    /// Step 6: the first rule that matches acts on the answer, and `by` then says so.
    async fn rule(
        &self,
        exchange: &mut Exchange,
        response: Response<Body>,
        by: &mut Option<By>,
    ) -> Result<Response<Body>, String> {
        let Exchange {
            id, rules, facts, ..
        } = exchange;
        let reads = (rules.changes || rules.breakpoints)
            && self.shared.session().rules().need_response_body(
                &rules.set,
                &facts.method,
                &facts.path,
            );
        let (mut response, body) = if reads {
            read_answer(response).await?
        } else {
            (response, None)
        };
        let seen = Seen {
            status: response.status().as_u16(),
            body: body.as_deref(),
        };
        let rule = (rules.changes || rules.breakpoints)
            .then(|| {
                let session = self.shared.session();
                session.rules().first(&rules.set, facts, seen).cloned()
            })
            .flatten();
        let Some(rule) = rule else {
            self.shared.log(*id, Step::Rule(None));
            return Ok(response);
        };

        let outcome = rules::run(&rule, seen.status, seen.body);
        // A rule that stopped the request does not stop its answer.
        let stops = outcome.stop && rules.breakpoints && rules.stopped.as_deref() != Some(&rule.id);
        // With the mocks off, only its breakpoint counts.
        let named = (rules.changes || stops).then(|| rule.name.clone());
        self.shared.log(*id, Step::Rule(named));
        if stops {
            exchange.stop_response.get_or_insert(Origin::Rule);
        }
        if !rules.changes {
            return Ok(response);
        }

        exchange.delay_ms = exchange.delay_ms.saturating_add(outcome.wait_ms);
        let changed = outcome.status.is_some() || outcome.body.is_some();
        if changed || outcome.wait_ms > 0 || outcome.drop {
            let step = Step::Changed {
                status: outcome.status,
                body: outcome.body.is_some(),
                wait_ms: outcome.wait_ms,
                dropped: outcome.drop,
            };
            self.shared.log(*id, step);
        }
        if outcome.drop {
            exchange.drop_by = Some(By::Rule(rule.name));
            return Ok(response);
        }
        if let Some(status) = outcome.status
            && let Ok(status) = StatusCode::from_u16(status)
        {
            *response.status_mut() = status;
        }
        if let Some(text) = outcome.body {
            mock::replace_body(&mut response, text);
        }
        if changed {
            response = mock::marked(response, &rule.name);
            *by = Some(By::Rule(rule.name));
        }
        Ok(response)
    }

    /// Steps 6 to 8, on the answer of the server or of a mock.
    async fn finish(
        &self,
        mut exchange: Exchange,
        response: Response<Body>,
        mut by: Option<By>,
    ) -> Response<Body> {
        let id = exchange.id;
        let response = match self.set_aside(&exchange, response, by.is_none()).await {
            Ok(response) => response,
            Err(reason) => return self.not_arrived(id, reason),
        };
        let mut response = match self.rule(&mut exchange, response, &mut by).await {
            Ok(response) => response,
            Err(reason) => return self.not_arrived(id, reason),
        };

        // 7. The response breakpoint.
        let stop = match exchange.asked_stop {
            Some(true) => exchange.stop_response.take().or(Some(Origin::Popup)),
            Some(false) => None,
            None => exchange.stop_response.take(),
        };
        self.shared
            .log(id, Step::ResponseBreakpoint(stop.is_some()));
        if let Some(origin) = stop {
            response = match self.shown(id, response).await {
                Ok(response) => response,
                Err(reason) => return self.not_arrived(id, reason),
            };
            let decision = self.shared.hold(id, Side::Response, origin).await;
            self.shared
                .captures()
                .change(id, |record| record.held = None);
            match decision {
                Decision::Continue => {}
                Decision::Change(changes) => {
                    if edited(&mut response, &changes, &exchange.facts) {
                        response = mock::marked(response, "breakpoint");
                        by = Some(By::Popup);
                        exchange.drop_by = None;
                    }
                }
                Decision::Answer { status, body } => {
                    response = given(status, &body, &exchange.facts);
                    by = Some(By::Popup);
                    exchange.drop_by = None;
                }
                Decision::Mock(mock) => {
                    let (mock, author) = picked(*mock);
                    self.shared.log(id, Step::Mocked(mock.name.clone()));
                    exchange.delay_ms = exchange.delay_ms.saturating_add(mock.delay_ms);
                    exchange.drop_by = None;
                    match mock.failure {
                        Some(Failure::NoConnection) => exchange.drop_by = Some(author),
                        Some(Failure::Timeout) => return self.stall_answer(id, author).await,
                        None => {
                            let folder = self.shared.folder().clone();
                            let folder = folder.as_deref();
                            response = match mock::response(&mock, folder, &exchange.facts).await {
                                Ok(response) => response,
                                Err(reason) => return self.not_arrived(id, reason),
                            };
                            by = Some(author);
                        }
                    }
                }
                Decision::Abort => exchange.drop_by = Some(By::Popup),
            }
        }
        match exchange.drop_by.take() {
            Some(by) => self.close(id, exchange.wait_ms(), by).await,
            None => self.deliver(exchange, response, by).await,
        }
    }

    /// Keeps the answer that is about to be held, for its popup to show. A stream has no end
    /// to wait for: only its head is shown.
    async fn shown(&self, id: u64, response: Response<Body>) -> Result<Response<Body>, String> {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let (response, body) = if is_stream(&response) {
            (response, Kept::default())
        } else {
            let (response, bytes) = collected(response).await?;
            (response, Kept::whole(bytes))
        };
        self.shared.captures().change(id, |record| {
            let message = Message { headers, body };
            record.held = Some(Answer { status, message });
        });
        Ok(response)
    }

    /// Step 8: the delay, then the app gets it.
    async fn deliver(
        &self,
        exchange: Exchange,
        response: Response<Body>,
        by: Option<By>,
    ) -> Response<Body> {
        let delay_ms = exchange.wait_ms();
        let Exchange {
            id,
            started,
            network,
            device,
            ..
        } = exchange;
        wait(delay_ms).await;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        self.delivering(id, delay_ms);
        self.shared.captures().change(id, |record| {
            let message = Message {
                headers,
                body: Kept::default(),
            };
            record.response = Some(Answer { status, message });
            // The app got what the server sent: there is no other side to show.
            if by.is_none() {
                record.server = None;
            }
        });
        self.shared.send(match by {
            None => Event::Response { id, status },
            Some(by) => Event::Answered { id, status, by },
        });
        self.shared.log(id, Step::Delivered { delay_ms });
        let response = self.listened(id, device, response);
        self.measured(id, started, paced(response, network))
    }

    /// A stream of events is told event by event.
    fn listened(&self, id: u64, device: DeviceId, response: Response<Body>) -> Response<Body> {
        if !is_stream(&response) {
            return response;
        }
        let Some(url) = self
            .shared
            .captures()
            .get(id)
            .and_then(|record| record.url.parse::<Uri>().ok())
        else {
            return response;
        };
        let host = url.host().unwrap_or_default().to_owned();
        let target = url
            .path_and_query()
            .map_or_else(String::new, ToString::to_string);
        live::listened(response, &self.shared, id, device, host, target)
    }

    /// The app is about to get what there is, after the delay.
    fn delivering(&self, id: u64, delay_ms: u64) {
        let now = Instant::now();
        self.shared.captures().change(id, |record| {
            record.marks.delivered = Some(now);
            record.marks.delay = Duration::from_millis(delay_ms);
        });
    }

    /// Keeps a copy of the answer of the server when a rule or a popup may give the app
    /// another one.
    async fn set_aside(
        &self,
        exchange: &Exchange,
        response: Response<Body>,
        of_server: bool,
    ) -> Result<Response<Body>, String> {
        let rules = &exchange.rules;
        let may_change = exchange.stop_response.is_some()
            || exchange.asked_stop == Some(true)
            || (rules.changes || rules.breakpoints)
                && self.shared.session().rules().may_act(
                    &rules.set,
                    &exchange.facts.method,
                    &exchange.facts.path,
                );
        if !of_server || !may_change || is_stream(&response) {
            return Ok(response);
        }
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let (response, bytes) = collected(response).await?;
        self.shared.captures().change(exchange.id, |record| {
            let message = Message {
                headers,
                body: Kept::whole(bytes),
            };
            record.server = Some(Answer { status, message });
        });
        Ok(response)
    }

    fn not_arrived(&self, id: u64, reason: String) -> Response<Body> {
        self.shared.send(Event::Failed { id, reason });
        let text = "The answer of the server did not arrive.\n";
        plain(StatusCode::BAD_GATEWAY, text)
    }

    /// What is known of the answer of the server as soon as it starts.
    fn noted(&self, id: u64, response: &Response<Body>) {
        let now = Instant::now();
        let link = response.extensions().get::<Link>().copied();
        let ip = response
            .extensions()
            .get::<HttpInfo>()
            .map(|info| info.remote_addr().ip());
        let version = match response.version() {
            Version::HTTP_2 => "HTTP/2",
            Version::HTTP_10 => "HTTP/1.0",
            _ => "HTTP/1.1",
        };
        let protocol = match link.and_then(|link| link.tls_version) {
            Some(tls) => format!("{version}, {tls}"),
            None => version.to_owned(),
        };
        self.shared.captures().change(id, |record| {
            record.marks.responded = Some(now);
            record.marks.connection = link.map(|link| link.opened);
            record.protocol = Some(protocol);
            record.server_ip = ip;
        });
    }

    /// The request with a copy of its body kept as it goes.
    fn copied(&self, id: u64, request: Request<Body>) -> Request<Body> {
        // With no body, all of it leaves with its head: there is nothing to wait for.
        if request.body().is_end_stream() {
            return request;
        }
        let shared = self.shared.clone();
        request.map(|body| {
            let sent = move |kept: Kept| {
                let now = Instant::now();
                shared.captures().change(id, |record| {
                    record.request.body = kept;
                    record.marks.sent = Some(now);
                });
            };
            Body::from(BoxBody::new(Measured::new(body, sent)))
        })
    }

    /// Says how long the answer took and how big it was, once the app has all of it.
    fn measured(&self, id: u64, started: Instant, response: Response<Body>) -> Response<Body> {
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let shared = self.shared.clone();
        response.map(|body| {
            let done = move |kept: Kept| {
                let size = kept.size;
                let ended = Instant::now();
                shared.captures().change(id, |record| {
                    record.marks.ended = Some(ended);
                    if let Some(answer) = &mut record.response {
                        answer.message.body = kept;
                    }
                });
                shared.send(Event::Done {
                    id,
                    duration: started.elapsed(),
                    size,
                    content_type,
                });
            };
            Body::from(BoxBody::new(Measured::new(body, done)))
        })
    }
}

impl HttpHandler for Handler {
    async fn handle_request(&mut self, ctx: &HttpContext, req: Request<Body>) -> RequestOrResponse {
        self.current = None;
        // Before anything else, and with the capture paused too: a proxy open to the network
        // must not carry the requests of whoever finds it.
        let asked = Asked {
            from: ctx.client_addr.ip(),
            method: req.method().clone(),
            uri: req.uri().clone(),
            agent: req
                .headers()
                .get(USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        };
        if let Some(response) = gate(&self.shared, asked).await {
            return response.into();
        }
        let Some(host) = req.uri().host().map(str::to_owned) else {
            return plain(StatusCode::BAD_REQUEST, "This is the Mockeca proxy.\n").into();
        };
        let settings = self.settings_of(ctx);
        if self.shared.paused() || !settings.captured {
            return self.pass(req, &host).await;
        }

        if req.method() != Method::CONNECT {
            refusals::settled(ctx.client_addr);
            if req.uri().scheme_str() == Some("https") {
                self.shared
                    .came_through(ctx.client_addr.ip(), self.via, &host);
            }
        }

        match self.shared.action(&host) {
            HostAction::Block => {
                self.shared.send(Event::Blocked { host });
                plain(StatusCode::FORBIDDEN, "Blocked by Mockeca.\n").into()
            }
            // With no internet nothing passes, read or not.
            HostAction::PassThrough if settings.network == NetworkProfile::Offline => {
                if req.method() == Method::CONNECT {
                    plain(StatusCode::BAD_GATEWAY, "No internet, says Mockeca.\n").into()
                } else {
                    mock::dropped().into()
                }
            }
            HostAction::PassThrough => {
                let listed = self.shared.hosts().policy.is_listed(&host);
                if listed || !settings.only_listed_hosts {
                    let host = host.clone();
                    self.shared.send(Event::PassedThrough { host, listed });
                }
                self.pass(req, &host).await
            }
            // The request that opens a tunnel says nothing; those inside it come next.
            HostAction::Read if req.method() == Method::CONNECT => {
                refusals::watch(ctx.client_addr, &self.shared, self.via);
                req.into()
            }
            HostAction::Read => match self.read(req, host, ctx.client_addr.ip()).await {
                RequestOrResponse::Request(request) if live::asks_for_socket(&request) => {
                    self.open_socket(request).await
                }
                decided => decided,
            },
        }
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        match self.current.take() {
            Some(exchange) => {
                self.noted(exchange.id, &res);
                let status = res.status().as_u16();
                self.shared.log(exchange.id, Step::Received { status });
                self.finish(exchange, res, None).await
            }
            None => res,
        }
    }

    async fn handle_error(&mut self, _ctx: &HttpContext, error: legacy::Error) -> Response<Body> {
        if let Some(Exchange { id, .. }) = self.current.take() {
            let reason = with_causes(&error);
            self.shared.send(Event::Failed { id, reason });
        }
        plain(
            StatusCode::BAD_GATEWAY,
            "Mockeca could not reach the server.\n",
        )
    }

    async fn should_intercept_connect(&mut self, ctx: &HttpContext, req: &Request<Body>) -> bool {
        !self.shared.paused()
            && self.settings_of(ctx).captured
            && req
                .uri()
                .host()
                .is_some_and(|host| self.shared.action(host) == HostAction::Read)
    }
}

/// Notices that the app stopped waiting for an answer that never comes.
struct Stalled<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for Stalled<'_> {
    fn drop(&mut self) {
        self.shared.send(Event::GaveUp { id: self.id });
    }
}

/// The answer as fast as the network of the device brings it.
fn paced(response: Response<Body>, network: NetworkProfile) -> Response<Body> {
    match network.bytes_per_second() {
        Some(speed) => response.map(|body| Body::from(BoxBody::new(Paced::new(body, speed)))),
        None => response,
    }
}

async fn wait(delay_ms: u64) {
    if delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
}

/// Takes in the body of an answer for the rules to look at; what goes on is the same bytes. A
/// stream of events has no end to wait for, and is left alone.
async fn read_answer(response: Response<Body>) -> Result<(Response<Body>, Option<String>), String> {
    if is_stream(&response) {
        return Ok((response, None));
    }
    let (response, bytes) = collected(response).await?;
    let text = encoding::decoded(response.headers(), &bytes)
        .and_then(|plain| String::from_utf8(plain.into_owned()).ok());
    Ok((response, text))
}

/// A stream of events has no end to wait for.
fn is_stream(response: &Response<Body>) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"))
}

/// The same answer with its whole body in hand.
async fn collected(response: Response<Body>) -> Result<(Response<Body>, Bytes), String> {
    let (parts, body) = response.into_parts();
    let collected = body.collect().await.map_err(|error| with_causes(&error))?;
    let trailers = collected.trailers().cloned();
    let bytes = collected.to_bytes();
    let whole = bytes.clone();
    let body = match trailers {
        Some(trailers) => {
            let frames = [Frame::data(bytes), Frame::trailers(trailers)];
            let stream = stream::iter(frames.map(Ok::<_, hudsucker::Error>));
            Body::from(StreamBody::new(stream))
        }
        None => Body::from(Full::new(bytes)),
    };
    Ok((Response::from_parts(parts, body), whole))
}

/// Reads a body that goes nowhere, so that the app can finish sending it.
async fn drain(request: Request<Body>) {
    let mut body = request.into_body();
    while let Some(Ok(_)) = body.frame().await {}
}

/// Reads the whole body, and gives back the request with the same bytes and what they say.
async fn buffered(req: Request<Body>) -> Result<(Request<Body>, String), String> {
    let (parts, body) = req.into_parts();
    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(error) => return Err(with_causes(&error)),
    };
    // Decompressed to be read; the bytes that go on are the ones that came.
    let text = encoding::decoded(&parts.headers, &bytes)
        .map(|plain| String::from_utf8_lossy(&plain).into_owned())
        .unwrap_or_default();
    Ok((
        Request::from_parts(parts, Body::from(Full::new(bytes))),
        text,
    ))
}

fn request_event(
    id: u64,
    method: &Method,
    uri: &Uri,
    host: String,
    via: u16,
    from: Option<IpAddr>,
) -> Event {
    Event::Request {
        id,
        method: method.to_string(),
        scheme: uri.scheme_str().unwrap_or("http").to_owned(),
        host,
        port: uri.port_u16(),
        target: uri
            .path_and_query()
            .map_or_else(|| "/".to_owned(), ToString::to_string),
        via,
        from,
        at: SystemTime::now(),
    }
}

/// A mock chosen at the popup, and who it says answered.
fn picked(mut mock: Mock) -> (Mock, By) {
    if mock.id.is_empty() {
        "breakpoint".clone_into(&mut mock.name);
        return (mock, By::Popup);
    }
    let by = By::Mock(mock.name.clone());
    (mock, by)
}

/// Puts what was changed at the popup in the held answer. A body that was edited goes plain, its
/// dynamic values filled in; one that was not goes as it came. `false` when nothing was changed.
fn edited(response: &mut Response<Body>, changes: &Changes, facts: &Facts) -> bool {
    let mut changed = false;
    if let Some(status) = changes.status
        && let Ok(status) = StatusCode::from_u16(status)
    {
        *response.status_mut() = status;
        changed = true;
    }
    if let Some(headers) = &changes.headers {
        replace_headers(response.headers_mut(), headers);
        changed = true;
    }
    if let Some(text) = &changes.body {
        let text = dynamic::body(text, facts);
        let headers = response.headers_mut();
        for name in FRAMING {
            headers.remove(name);
        }
        headers.insert(CONTENT_LENGTH, text.len().into());
        *response.body_mut() = Body::from(text);
        changed = true;
    }
    changed
}

/// The headers that say how a body travels.
const FRAMING: [HeaderName; 3] = [CONTENT_LENGTH, TRANSFER_ENCODING, CONTENT_ENCODING];

/// Puts the typed headers in place of those of a message. Those that frame its body stay: they
/// are of the body and not typed. A name or a value that cannot be sent is left out.
fn replace_headers(headers: &mut HeaderMap, typed: &[(String, String)]) {
    let framing: Vec<(HeaderName, HeaderValue)> = FRAMING
        .into_iter()
        .filter_map(|name| {
            let value = headers.get(&name)?.clone();
            Some((name, value))
        })
        .collect();
    headers.clear();
    for (name, value) in typed {
        let name = HeaderName::from_bytes(name.trim().as_bytes());
        if let (Ok(name), Ok(value)) = (name, HeaderValue::from_str(value)) {
            headers.append(name, value);
        }
    }
    for name in FRAMING {
        headers.remove(name);
    }
    headers.extend(framing);
}

/// The held request with what was changed at its popup, and `facts` as it goes now. The headers
/// that frame the body are those of the body that goes, whatever was typed.
fn changed(facts: &mut Facts, req: Request<Body>, changes: &Changes) -> Request<Body> {
    let (mut parts, mut body) = req.into_parts();
    if let Some(method) = &changes.method
        && let Ok(method) = Method::from_bytes(method.as_bytes())
    {
        facts.method = method.to_string();
        parts.method = method;
    }
    if let Some(target) = &changes.target
        && let Some(uri) = retargeted(&parts.uri, target)
    {
        uri.path().clone_into(&mut facts.path);
        uri.query().unwrap_or_default().clone_into(&mut facts.query);
        parts.uri = uri;
    }

    if let Some(headers) = &changes.headers {
        replace_headers(&mut parts.headers, headers);
    }
    if let Some(text) = &changes.body {
        // It goes plain, and its length with it.
        for name in FRAMING {
            parts.headers.remove(name);
        }
        parts.headers.insert(CONTENT_LENGTH, text.len().into());
        facts.body.clone_from(text);
        body = Body::from(Full::new(Bytes::from(text.clone())));
    }
    facts.headers = parts.headers.clone();
    Request::from_parts(parts, body)
}

/// `uri` with another path and query, on the same server.
fn retargeted(uri: &Uri, target: &str) -> Option<Uri> {
    if !target.starts_with('/') {
        return None;
    }
    let mut parts = uri.clone().into_parts();
    parts.path_and_query = Some(target.parse().ok()?);
    Uri::from_parts(parts).ok()
}

/// A JSON given at a breakpoint.
/// What was typed at the popup, its dynamic values filled in.
fn given(status: u16, body: &str, facts: &Facts) -> Response<Body> {
    mock::marked(mock::json(status, dynamic::body(body, facts)), "breakpoint")
}

/// For a body that stopped half way.
fn not_received() -> RequestOrResponse {
    plain(StatusCode::BAD_REQUEST, "The request did not arrive.\n").into()
}

fn plain(status: StatusCode, text: &'static str) -> Response<Body> {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status;
    response
}

/// `hyper` says little on its own: the useful part is in the causes.
fn with_causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text = format!("{text}: {next}");
        cause = next.source();
    }
    text
}
