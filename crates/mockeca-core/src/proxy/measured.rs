//! A body on its way to the app, that says how long it was once it is over.

use std::{
    pin::Pin,
    task::{Context, Poll},
};

use hudsucker::{
    Body, Error,
    hyper::body::{Body as HttpBody, Bytes, Frame, SizeHint},
};

pub struct Measured {
    body: Body,
    size: u64,
    report: Option<Box<dyn FnOnce(u64) + Send + Sync>>,
}

impl Measured {
    /// `report` is called once, with the bytes that went through: when the body ends, or when
    /// it is let go before that. The bytes and what is known of their length stay as they are.
    pub fn new(body: Body, report: impl FnOnce(u64) + Send + Sync + 'static) -> Self {
        Self {
            body,
            size: 0,
            report: Some(Box::new(report)),
        }
    }

    fn over(&mut self) {
        if let Some(report) = self.report.take() {
            report(self.size);
        }
    }
}

impl HttpBody for Measured {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        match &frame {
            Poll::Ready(Some(Ok(frame))) => {
                self.size += frame.data_ref().map_or(0, |data| data.len() as u64);
            }
            Poll::Ready(Some(Err(_)) | None) => self.over(),
            Poll::Pending => {}
        }
        if self.body.is_end_stream() {
            self.over();
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Measured {
    fn drop(&mut self) {
        self.over();
    }
}
