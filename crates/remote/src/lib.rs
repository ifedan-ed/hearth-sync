//! Hearth's sync API over HTTP, behind the core's `Remote` interface.
//!
//! Owns: every request of the contract (see the `CONTRACT` file at the
//! repository's root for the document and the commit of it this code
//! implements), their encoding and decoding, the one place where an error
//! answer is turned into the engine's error classes, sign-in of a device,
//! and the keeping and rotation of its token.
//!
//! It implements the contract and nothing else: no `WebDAV`, no other
//! server. It decides nothing about sync; it tells the core exactly what
//! the server said.
//!
//! The parts:
//!
//! - `http`: one request and its answer; whether an answer is Hearth's,
//!   of the instance connected to, a refusal or lost.
//! - `wire`: the contract's JSON shapes, checked into the core's types.
//! - `client`: [`HttpRemote`], the core's `Remote`, with token rotation
//!   and the wait that can be ended early.
//! - `grant`: [`SignIn`], the device grant.
//! - `token`: [`TokenStore`], where the token is kept; `token_file`:
//!   the file form of it (Unix).
//!
//! Invariants of the whole crate (each module states its own):
//!
//! - A request is sent once; no write is ever repeated here.
//! - The token goes only to the origin given at sign-in, over HTTPS (or
//!   to a loopback address), and never into a log, an error text or a
//!   `Debug` output: no type that holds a token, the grant's verifier or
//!   an answer's body derives `Debug` (the tests format each of them).
//! - Nothing of an answer is passed on unchecked, and nothing is passed
//!   on from an answer that is not Hearth's or not this instance's.
//!
//! The transport is blocking and speaks HTTP/1.1 with keep-alive: the
//! core's interfaces are synchronous and it runs one step at a time
//! (docs/decisions.md has the choice and when it is looked at again).
#![forbid(unsafe_code)]
#![warn(clippy::pedantic)]

mod client;
mod grant;
mod http;
mod pace;
mod token;
#[cfg(any(unix, windows))]
mod token_file;
mod wire;

#[cfg(test)]
mod tests;

pub use client::{HttpRemote, WaitGate, user_agent};
pub use grant::{Approval, Connected, Grant, GrantError, Poll, SignIn};
pub use http::{AddressError, Origin};
pub use token::{StoredToken, TokenStore, TokenStoreError, is_sync_token};
#[cfg(any(unix, windows))]
pub use token_file::FileTokenStore;
