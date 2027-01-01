//! A body on its way through, that says what it carried once it is over.

use std::{
    pin::Pin,
    task::{Context, Poll},
};

use hudsucker::{
    Body, Error,
    hyper::body::{Body as HttpBody, Bytes, Frame, SizeHint},
};

use crate::capture::{BODY_LIMIT, Kept};

pub struct Measured {
    body: Body,
    size: u64,
    /// A copy of what went through, while it fits.
    copy: Vec<u8>,
    report: Option<Box<dyn FnOnce(Kept) + Send + Sync>>,
}

impl Measured {
    /// `report` is called once, with what went through: when the body ends, or when it is let
    /// go before that. The bytes and what is known of their length stay as they are.
    pub fn new(body: Body, report: impl FnOnce(Kept) + Send + Sync + 'static) -> Self {
        Self {
            body,
            size: 0,
            copy: Vec::new(),
            report: Some(Box::new(report)),
        }
    }

    fn take(&mut self, data: &Bytes) {
        self.size += data.len() as u64;
        if self.size <= BODY_LIMIT as u64 {
            self.copy.extend_from_slice(data);
        } else {
            self.copy = Vec::new();
        }
    }

    fn over(&mut self) {
        if let Some(report) = self.report.take() {
            let bytes = Bytes::from(std::mem::take(&mut self.copy));
            report(Kept {
                bytes,
                size: self.size,
            });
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
                if let Some(data) = frame.data_ref() {
                    self.take(data);
                }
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
