//! What the live messages screen asks the engine.

use mockeca_core::{capture::Direction, proxy::RunningProxy};

use crate::{Engine, lock};

#[uniffi::export]
impl Engine {
    /// The text of a message, while it is kept. `None` for a binary one.
    pub fn message_text(&self, id: u64, seq: u64) -> Option<String> {
        let message = lock(&self.proxy).as_ref()?.message(id, seq)?;
        if !message.text || (message.data.is_empty() && message.size > 0) {
            return None;
        }
        String::from_utf8(message.data.into()).ok()
    }

    /// Holds the messages of the servers until they are released.
    pub fn set_hold_messages(&self, hold: bool) {
        self.ask(|proxy| proxy.set_hold_messages(hold));
    }

    /// Sends a message of the user's own. False when the connection is over.
    pub fn send_message(&self, id: u64, to_app: bool, text: String) -> bool {
        let direction = if to_app {
            Direction::ToApp
        } else {
            Direction::ToServer
        };
        self.ask(|proxy| proxy.send_message(id, direction, text))
            .unwrap_or_default()
    }

    /// Lets a held message go on to the app, with `text` in its place when given.
    pub fn release_message(&self, id: u64, seq: u64, text: Option<String>) -> bool {
        self.ask(|proxy| proxy.release_message(id, seq, text))
            .unwrap_or_default()
    }

    pub fn discard_message(&self, id: u64, seq: u64) -> bool {
        self.ask(|proxy| proxy.discard_message(id, seq))
            .unwrap_or_default()
    }

    pub fn drop_connection(&self, id: u64) -> bool {
        self.ask(|proxy| proxy.drop_connection(id))
            .unwrap_or_default()
    }
}

impl Engine {
    fn ask<T>(&self, question: impl FnOnce(&RunningProxy) -> T) -> Option<T> {
        lock(&self.proxy).as_ref().map(question)
    }
}
