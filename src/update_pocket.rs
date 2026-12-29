//! On a phone new versions come from its store, so there is nothing to look for here.

use rune::{Tx, Waker};

use crate::app::App;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "com.usesandstone.Sandstone";
/// Only a computer has copies that update themselves.
pub const OWN: bool = false;

pub struct Updates {
    pub ready: Option<String>,
}

impl Updates {
    pub fn start(_: Waker) -> Updates {
        Updates { ready: None }
    }

    pub fn quitting(&mut self) {}
}

pub fn look(s: &mut App, tx: &mut Tx) {
    s.say(format!("Sandstone {VERSION}. New versions come from the store of your phone"), None, tx);
}

pub fn restart(_: &mut App, _: &mut Tx) {}

pub fn poll(_: &mut App, _: &mut Tx) -> bool {
    false
}
