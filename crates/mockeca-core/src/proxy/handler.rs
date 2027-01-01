//! What happens to one request, in the order of SPEC section 3.

use std::{
    error::Error,
    sync::{Arc, atomic::Ordering},
    time::{Duration, SystemTime},
};

use http_body_util::{BodyExt, Full};
use hudsucker::{
    Body, HttpContext, HttpHandler, RequestOrResponse,
    hyper::{Method, Request, Response, StatusCode, Uri},
    hyper_util::client::legacy,
};

use super::{By, Decision, Event, Origin, Shared, Side, Step};
use crate::{
    hosts::HostAction,
    matching::Call,
    mock,
    project::Unmatched,
    session::{InForce, Reply},
};

/// What is left to do with a request once something answers it.
#[derive(Clone)]
struct Exchange {
    id: u64,
    /// The delay before the app gets the answer, of the endpoint and of the mock.
    delay_ms: u64,
    stop_response: Option<Origin>,
}

/// `hudsucker` clones it for each request, so `current` pairs a response with its request.
#[derive(Clone)]
pub struct Handler {
    shared: Arc<Shared>,
    current: Option<Exchange>,
}

impl Handler {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            current: None,
        }
    }

    /// A request to a host that is read.
    async fn read(&mut self, req: Request<Body>, host: String) -> RequestOrResponse {
        let shared = self.shared.clone();
        let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
        let method = req.method().clone();
        let uri = req.uri().clone();
        let path = uri.path();
        shared.send(request_event(id, &method, &uri, host.clone()));
        shared.log(id, Step::Host);

        // The body is taken in only when choosing the endpoint needs it.
        let needs_body = shared.session().needs_body(method.as_str(), &host, path);
        let (req, body) = if needs_body {
            match buffered(req).await {
                Ok(read) => read,
                Err(reason) => {
                    shared.send(Event::Failed { id, reason });
                    return plain(StatusCode::BAD_REQUEST, "The request did not arrive.\n").into();
                }
            }
        } else {
            (req, String::new())
        };

        // 2. The endpoint.
        let (endpoint_id, endpoint) = {
            let session = shared.session();
            let found = session.find(&Call {
                method: method.as_str(),
                host: &host,
                path,
                query: uri.query().unwrap_or_default(),
                body: &body,
            });
            let endpoint = found
                .as_ref()
                .and_then(|found| session.endpoint(&found.id))
                .cloned();
            (found.map(|found| found.id), endpoint)
        };
        shared.log(id, Step::Endpoint(endpoint_id.clone()));
        let mut exchange = Exchange {
            id,
            delay_ms: 0,
            stop_response: None,
        };

        // 3. The request breakpoint.
        let stops_here = endpoint
            .as_ref()
            .is_some_and(|endpoint| endpoint.breakpoint.request);
        let origin = if shared.stops(&method, &host, path) {
            Some(Origin::App)
        } else {
            stops_here.then_some(Origin::Project)
        };
        shared.log(id, Step::RequestBreakpoint(origin.is_some()));
        if let Some(origin) = origin
            && let Decision::Answer { status, body } = shared.hold(id, Side::Request, origin).await
        {
            // An answer given at the popup is final.
            let answer = given(status, body);
            return self.deliver(exchange, answer, Some(By::Popup)).await.into();
        }

        // 4. Who answers.
        let (reply, source) = shared
            .session()
            .choose(endpoint_id.as_deref(), InForce::default());
        shared.log(id, Step::Choice(Some(source)));
        if let Some(endpoint) = &endpoint {
            exchange.delay_ms = endpoint.respond.delay_ms();
            exchange.stop_response = endpoint.breakpoint.response.then_some(Origin::Project);
        }

        // 5. The response.
        match reply {
            Reply::Mock(mock) => {
                exchange.delay_ms += mock.delay_ms;
                let response = mock::response(&mock);
                self.finish(exchange, response, Some(By::Mock(mock.name)))
                    .await
                    .into()
            }
            Reply::Unmatched(Unmatched::Error { status }) => {
                let response = mock::no_mock(status);
                self.finish(exchange, response, Some(By::NoMock))
                    .await
                    .into()
            }
            // The other replies come with their own changes.
            _ => {
                self.current = Some(exchange);
                req.into()
            }
        }
    }

    /// Steps 6 and 7, on the answer of the server or of a mock.
    async fn finish(
        &self,
        exchange: Exchange,
        mut response: Response<Body>,
        mut by: Option<By>,
    ) -> Response<Body> {
        let id = exchange.id;
        // 6. The rules, which come with their own change.
        self.shared.log(id, Step::Rule(None));

        // 7. The response breakpoint.
        self.shared.log(
            id,
            Step::ResponseBreakpoint(exchange.stop_response.is_some()),
        );
        if let Some(origin) = exchange.stop_response.clone()
            && let Decision::Answer { status, body } =
                self.shared.hold(id, Side::Response, origin).await
        {
            response = given(status, body);
            by = Some(By::Popup);
        }
        self.deliver(exchange, response, by).await
    }

    /// Step 8: the delay, then the app gets it.
    async fn deliver(
        &self,
        exchange: Exchange,
        response: Response<Body>,
        by: Option<By>,
    ) -> Response<Body> {
        let Exchange { id, delay_ms, .. } = exchange;
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        let status = response.status().as_u16();
        self.shared.send(match by {
            None => Event::Response { id, status },
            Some(by) => Event::Answered { id, status, by },
        });
        self.shared.log(id, Step::Delivered { delay_ms });
        response
    }
}

impl HttpHandler for Handler {
    async fn handle_request(
        &mut self,
        _ctx: &HttpContext,
        req: Request<Body>,
    ) -> RequestOrResponse {
        self.current = None;
        let Some(host) = req.uri().host().map(str::to_owned) else {
            // Someone opened the address of the proxy as if it were a site.
            return plain(StatusCode::BAD_REQUEST, "This is the Mockeca proxy.\n").into();
        };
        if self.shared.paused() {
            return req.into();
        }

        match self.shared.action(&host) {
            HostAction::Block => {
                self.shared.send(Event::Blocked { host });
                plain(StatusCode::FORBIDDEN, "Blocked by Mockeca.\n").into()
            }
            HostAction::PassThrough => {
                let listed = self.shared.hosts().policy.is_listed(&host);
                self.shared.send(Event::PassedThrough { host, listed });
                req.into()
            }
            // The request that opens a tunnel says nothing; those inside it come next.
            HostAction::Read if req.method() == Method::CONNECT => req.into(),
            HostAction::Read => self.read(req, host).await,
        }
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        match self.current.take() {
            Some(exchange) => self.finish(exchange, res, None).await,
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

    async fn should_intercept_connect(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        !self.shared.paused()
            && req
                .uri()
                .host()
                .is_some_and(|host| self.shared.action(host) == HostAction::Read)
    }
}

/// Reads the whole body, and gives back the request with the same bytes.
async fn buffered(req: Request<Body>) -> Result<(Request<Body>, String), String> {
    let (parts, body) = req.into_parts();
    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(error) => return Err(with_causes(&error)),
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok((
        Request::from_parts(parts, Body::from(Full::new(bytes))),
        text,
    ))
}

fn request_event(id: u64, method: &Method, uri: &Uri, host: String) -> Event {
    Event::Request {
        id,
        method: method.to_string(),
        scheme: uri.scheme_str().unwrap_or("http").to_owned(),
        host,
        port: uri.port_u16(),
        target: uri
            .path_and_query()
            .map_or_else(|| "/".to_owned(), ToString::to_string),
        at: SystemTime::now(),
    }
}

/// A JSON given at a breakpoint.
fn given(status: u16, body: String) -> Response<Body> {
    mock::marked(mock::json(status, body), "breakpoint")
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
