// SPDX-License-Identifier: AGPL-3.0-only

//! What the methods of a trait with the macro are like for those who write
//! and who call them.

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::executor::block_on;
use usir_async_trait::async_trait;

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Something with a lifetime among its parameters.
struct Nonce<'a>(&'a str);

#[async_trait]
trait Gateway: Send + Sync {
    /// Has no body, and takes and gives nothing.
    async fn log_out(&self);

    async fn send(&self, room: &str, body: &str) -> Result<String, String>;

    async fn sign_in(&self, nonce: Nonce<'_>, via: &[String], reason: Option<&str>) -> usize;

    async fn find(&self, is_shown: &(dyn for<'e> Fn(&'e str) -> bool + Send + Sync)) -> Vec<String>;

    async fn friend(&self, known: bool) -> Result<Arc<dyn Gateway>, String>;

    async fn grown(&self, name: String) -> String;

    async fn hold(&self, named: Arc<()>, unnamed: Arc<()>);

    async fn name(&self) -> &str;

    async fn renamed(&mut self, name: &str) -> &str;

    /// With a body that implementations need not have.
    async fn greeting(&self, who: &str) -> String {
        format!("{}: hello {who}", self.name().await)
    }

    fn is_open(&self) -> bool {
        true
    }
}

struct Client {
    name: String,
    sent: Mutex<Vec<String>>,
}

impl Client {
    fn new() -> Self {
        Self {
            name: "client".to_owned(),
            sent: Mutex::default(),
        }
    }
}

#[async_trait]
impl Gateway for Client {
    async fn log_out(&self) {
        self.sent.lock().expect("not poisoned").clear();
    }

    async fn send(&self, room: &str, body: &str) -> Result<String, String> {
        if body.is_empty() {
            return Err(format!("{room}: nothing to send"));
        }
        futures::future::ready(()).await;
        self.sent.lock().expect("not poisoned").push(body.to_owned());
        Ok(format!("{room}: {body}"))
    }

    async fn sign_in(&self, nonce: Nonce<'_>, via: &[String], reason: Option<&str>) -> usize {
        nonce.0.len() + via.len() + reason.map_or(0, str::len)
    }

    async fn find(&self, is_shown: &(dyn for<'e> Fn(&'e str) -> bool + Send + Sync)) -> Vec<String> {
        let sent = self.sent.lock().expect("not poisoned");
        sent.iter().filter(|body| is_shown(body)).cloned().collect()
    }

    async fn friend(&self, known: bool) -> Result<Arc<dyn Gateway>, String> {
        if known {
            return Ok(Arc::new(Client::new()));
        }
        Ok(Arc::new(Client {
            name: "stranger".to_owned(),
            sent: Mutex::default(),
        }))
    }

    async fn grown(&self, mut name: String) -> String {
        name.push('+');
        name
    }

    async fn hold(&self, _named: Arc<()>, _: Arc<()>) {
        futures::pending!();
    }

    async fn name(&self) -> &str {
        &self.name
    }

    async fn renamed(&mut self, name: &str) -> &str {
        self.name = name.to_owned();
        &self.name
    }
}

/// The reason for this macro: the method has one lifetime and no conditions.
/// Only such a method fits a pointer to a function for any lifetime.
#[test]
fn all_references_have_one_lifetime_without_conditions() {
    let _: for<'a> fn(&'a Client) -> Boxed<'a, ()> = <Client as Gateway>::log_out;
    let _: for<'a> fn(&'a Client, &'a str, &'a str) -> Boxed<'a, Result<String, String>> = <Client as Gateway>::send;
    let _: for<'a> fn(&'a Client, Nonce<'a>, &'a [String], Option<&'a str>) -> Boxed<'a, usize> =
        <Client as Gateway>::sign_in;
}

#[test]
fn the_trait_is_used_as_a_trait_object_on_any_thread() {
    let gateway: Arc<dyn Gateway> = Arc::new(Client::new());
    let there = gateway.clone();
    let sent = std::thread::spawn(move || block_on(there.send("room", "one"))).join();
    assert_eq!(sent.expect("no panic"), Ok("room: one".to_owned()));
    assert_eq!(
        block_on(gateway.send("room", "")),
        Err("room: nothing to send".to_owned())
    );
    assert_eq!(block_on(gateway.find(&|body| body.starts_with('o'))), ["one"]);
    block_on(gateway.log_out());
    assert!(block_on(gateway.find(&|_| true)).is_empty());
    assert!(gateway.is_open());
}

/// The arguments may live for different times, all longer than the future.
#[test]
fn arguments_live_as_long_as_they_like() {
    let gateway = Client::new();
    let via = ["hs1.example".to_owned()];
    let signed_in = {
        let nonce = "nonce".to_owned();
        block_on(gateway.sign_in(Nonce(&nonce), &via, Some("why")))
    };
    assert_eq!(signed_in, 5 + 1 + 3);
}

/// Also with `return`, which comes before the compiler knows what the future
/// gives.
#[test]
fn a_method_gives_a_trait_object() {
    let gateway = Client::new();
    for (known, name) in [(true, "client"), (false, "stranger")] {
        let friend = block_on(gateway.friend(known)).expect("a friend");
        assert_eq!(block_on(friend.name()), name);
    }
}

#[test]
fn a_method_may_have_a_body_in_the_trait() {
    assert_eq!(block_on(Client::new().greeting("you")), "client: hello you");
}

#[test]
fn an_argument_may_change() {
    let mut client = Client::new();
    assert_eq!(block_on(client.grown("a".to_owned())), "a+");
    assert_eq!(block_on(client.renamed("new")), "new");
}

/// As with any `async fn`, also those that the body does not use.
#[test]
fn the_future_keeps_its_arguments() {
    let held = Arc::new(());
    let client = Client::new();
    let mut future = client.hold(held.clone(), held.clone());
    assert!((&mut future).now_or_never().is_none());
    assert_eq!(Arc::strong_count(&held), 3);
    drop(future);
    assert_eq!(Arc::strong_count(&held), 1);
}
