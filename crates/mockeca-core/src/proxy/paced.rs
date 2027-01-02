//! A body that arrives no faster than a network would bring it.

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, ready},
    time::Duration,
};

use hudsucker::{
    Body, Error,
    hyper::body::{Body as HttpBody, Bytes, Frame, SizeHint},
};
use tokio::time::{Sleep, sleep};

pub struct Paced {
    body: Body,
    bytes_per_second: u64,
    /// A frame on its way, and when it gets there.
    held: Option<(Frame<Bytes>, Pin<Box<Sleep>>)>,
}

impl Paced {
    pub fn new(body: Body, bytes_per_second: u64) -> Self {
        Self {
            body,
            bytes_per_second: bytes_per_second.max(1),
            held: None,
        }
    }

    fn held_bytes(&self) -> u64 {
        let data = self.held.as_ref().and_then(|(frame, _)| frame.data_ref());
        data.map_or(0, |data| data.len() as u64)
    }
}

impl HttpBody for Paced {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        if self.held.is_none() {
            let frame = match ready!(Pin::new(&mut self.body).poll_frame(cx)) {
                Some(Ok(frame)) => frame,
                over => return Poll::Ready(over),
            };
            let size = frame.data_ref().map_or(0, Bytes::len) as u64;
            let micros = size.saturating_mul(1_000_000) / self.bytes_per_second;
            let travel = Box::pin(sleep(Duration::from_micros(micros)));
            self.held = Some((frame, travel));
        }
        if let Some((_, travel)) = &mut self.held {
            ready!(travel.as_mut().poll(cx));
        }
        Poll::Ready(self.held.take().map(|(frame, _)| Ok(frame)))
    }

    fn is_end_stream(&self) -> bool {
        self.held.is_none() && self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let held = self.held_bytes();
        let inner = self.body.size_hint();
        let mut hint = SizeHint::new();
        if let Some(upper) = inner.upper() {
            hint.set_upper(upper.saturating_add(held));
        }
        hint.set_lower(inner.lower().saturating_add(held));
        hint
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use http_body_util::BodyExt;

    use super::*;

    #[tokio::test]
    async fn a_body_takes_the_time_its_size_needs() {
        let sent = vec![7; 20_000];
        let paced = Paced::new(Body::from(sent.clone()), 100_000);
        let started = Instant::now();

        let arrived = paced.collect().await.unwrap().to_bytes();

        assert_eq!(arrived, sent);
        assert!(started.elapsed() >= Duration::from_millis(200));
    }
}
