//! The Jarvis engine: the store and the JSON-lines protocol behind the HUD.

#![warn(unreachable_pub)]

#[cfg(test)]
mod deleted_words;
pub mod domain;
pub mod gateway;
pub mod github;
pub mod helper;
pub mod host;
pub mod lines;
pub mod protocol;
pub mod serve;
pub mod stdio;
pub mod store;
pub mod tailnet;
pub mod work;
