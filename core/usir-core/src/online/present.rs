// SPDX-License-Identifier: AGPL-3.0-only

//! What there is of the account on this phone, for whoever shows or uses it:
//! what works for the account while it is logged in, and otherwise what the
//! phone has kept.

use std::future::{pending, ready};
use std::pin::Pin;
use std::sync::Arc;

use futures::future::Either;
use futures::stream::{BoxStream, select, unfold};
use futures::{Stream, StreamExt};
use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::error::codes;
use usir_types::{ErrorKind, LifecycleState, Result, UserId, UsirError};

use super::{Modules, Online};
use crate::account::{Account, State};

/// What there is of the account on this phone.
#[derive(Clone)]
#[expect(clippy::large_enum_variant, reason = "there is one, and mostly it is the large one")]
pub enum Present {
    /// No account, or one whose archive cannot be opened.
    Nothing,
    /// An account that is not logged in, or for which everything rests, as
    /// while a backup comes in. What this phone has of it can be read, and
    /// stays as it is.
    Kept(Kept),
    /// An account that is logged in, with what works for it.
    AtWork(Modules),
}

/// What this phone has of an account for which nothing is at work.
#[derive(Clone)]
pub struct Kept {
    /// The account.
    pub user_id: UserId,
    /// Its archive. Only to be read; but where there is no login
    /// ([`codes::NO_SESSION`]) it takes in what the user has seen, and lets go
    /// of what they do not need any more.
    pub archive: Arc<SqlArchive>,
}

impl Present {
    /// The archive of the account.
    pub fn archive(&self) -> Option<&Arc<SqlArchive>> {
        match self {
            Self::Nothing => None,
            Self::Kept(kept) => Some(&kept.archive),
            Self::AtWork(modules) => Some(&modules.archive),
        }
    }

    fn is_the_same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nothing, Self::Nothing) => true,
            (Self::Kept(one), Self::Kept(other)) => Arc::ptr_eq(&one.archive, &other.archive),
            (Self::AtWork(one), Self::AtWork(other)) => Arc::ptr_eq(&one.identity, &other.identity),
            _ => false,
        }
    }
}

impl Online {
    /// What there is of the account right now. Waits when the login has only
    /// just begun, or when what works for it is made anew.
    pub async fn present(&self) -> Result<Present> {
        self.calls().present().await
    }

    /// Calls `work` with what works for the account. Waits when the login has
    /// only just begun. Fails with `USIR_CLIENT_NO_SESSION` without a login,
    /// and with `USIR_CLIENT_CLOSED` while everything rests, or when the
    /// modules end before `work` does; that stops where it is then. When they
    /// end because the system suspends the app, `work` took too long
    /// (`USIR_CLIENT_TIMEOUT`). When `work` fails because the server says that
    /// the login is over, it is over here as well.
    ///
    /// What this gives does not hold on to the app: a task that goes on by
    /// itself ends when the app closes.
    pub fn with<T, F, W>(&self, work: W) -> impl Future<Output = Result<T>> + use<T, F, W>
    where
        F: Future<Output = Result<T>>,
        W: FnOnce(Modules) -> F,
    {
        self.calls().with(work)
    }

    /// The same for what makes its calls later.
    pub(super) fn calls(&self) -> Calls {
        Calls {
            view: self.view(),
            account: self.account.clone(),
            lifecycle: self.host.lifecycle(),
        }
    }

    /// Follows something of the account for as long as the app is open,
    /// whoever logs in and out: `open` makes a stream of it out of what there
    /// is, and when that is something else a new stream takes its place. So
    /// each begins with how it is now, such as a whole list. Nothing comes
    /// while what works for the account is made anew.
    ///
    /// The stream that `open` makes is the only one to keep the [`Modules`] it
    /// was given. It is to be read all the time: they end with it.
    pub fn follow<S>(&self, open: impl Fn(Present) -> S + Send + 'static) -> BoxStream<'static, S::Item>
    where
        S: Stream + Send + 'static,
        S::Item: Send + 'static,
    {
        let following = Following {
            view: self.view(),
            has_changed: true,
            of: None,
            stream: None,
            open,
        };
        let next = |mut following: Following<S, _>| async {
            let item = following.next().await?;
            Some((item, following))
        };
        unfold(following, next).boxed()
    }

    fn view(&self) -> View {
        View {
            account: self.account.states(),
            modules: self.modules.clone(),
            rest_for: self.resting.wanted(),
        }
    }
}

/// [`Online::with`] without the app: this does not hold on to it either, and
/// fails once it is closed.
#[derive(Clone)]
pub(super) struct Calls {
    view: View,
    account: Account,
    lifecycle: watch::Receiver<LifecycleState>,
}

impl Calls {
    pub(super) async fn present(&self) -> Result<Present> {
        let mut view = self.view.clone();
        loop {
            if let Some(present) = view.now() {
                return Ok(present);
            }
            if !view.changed().await {
                return Err(closing());
            }
        }
    }

    pub(super) async fn with<T, F, W>(self, work: W) -> Result<T>
    where
        F: Future<Output = Result<T>>,
        W: FnOnce(Modules) -> F,
    {
        let Self {
            mut view,
            account,
            lifecycle,
        } = self;
        let modules = loop {
            match view.now() {
                Some(Present::AtWork(modules)) => break modules,
                Some(_) if view.is_logged_in() => return Err(UsirError::closed("everything rests")),
                Some(_) => return Err(UsirError::no_session()),
                None if view.changed().await => {}
                None => return Err(closing()),
            }
        };
        let device = modules.login.device_id.clone();
        let done = tokio::select! {
            biased;
            done = work(modules) => done,
            _ = view.modules.changed() => Err(cut_short(*lifecycle.borrow())),
        };
        if let Err(refusal) = &done {
            account.refused(&device, refusal).await;
        }
        done
    }
}

/// What `says` has now, and whenever that changes.
pub(super) fn values<T: Clone + Send + Sync + 'static>(mut says: watch::Receiver<T>) -> BoxStream<'static, T> {
    says.mark_changed();
    let next = |mut says: watch::Receiver<T>| async {
        says.changed().await.ok()?;
        let now = says.borrow_and_update().clone();
        Some((now, says))
    };
    unfold(says, next).boxed()
}

/// Both in one: how they are once each has said it, and then whenever one of
/// them says something else.
pub fn together<A, B>(one: BoxStream<'static, A>, other: BoxStream<'static, B>) -> BoxStream<'static, (A, B)>
where
    A: Clone + Send + 'static,
    B: Clone + Send + 'static,
{
    let mut now = (None, None);
    let both = select(one.map(Either::Left), other.map(Either::Right)).filter_map(move |news| {
        match news {
            Either::Left(news) => now.0 = Some(news),
            Either::Right(news) => now.1 = Some(news),
        }
        ready(now.0.clone().zip(now.1.clone()))
    });
    both.boxed()
}

/// Leaves out what is the same as the one before it.
pub fn changes_only<T>(states: BoxStream<'static, T>) -> BoxStream<'static, T>
where
    T: Clone + PartialEq + Send + 'static,
{
    let mut last = None;
    let is_news = move |now: &T| {
        let is_news = last.as_ref() != Some(now);
        if is_news {
            last = Some(now.clone());
        }
        ready(is_news)
    };
    states.filter(is_news).boxed()
}

/// Why a call stops there when the modules have ended.
fn cut_short(lifecycle: LifecycleState) -> UsirError {
    match lifecycle {
        LifecycleState::Suspending => UsirError::new(ErrorKind::Network, codes::TIMEOUT, "the system suspends the app"),
        _ => UsirError::closed("what works for the account has ended"),
    }
}

fn closing() -> UsirError {
    UsirError::closed("the app is closing")
}

/// Sees what there is of the account.
#[derive(Clone)]
struct View {
    account: watch::Receiver<State>,
    modules: watch::Receiver<Option<Modules>>,
    /// For how many everything is to rest.
    rest_for: watch::Receiver<usize>,
}

impl View {
    /// What there is now; `None` for the moment that it takes to make what
    /// works for the account.
    fn now(&mut self) -> Option<Present> {
        let modules = self.modules.borrow_and_update().clone();
        let rests = *self.rest_for.borrow_and_update() > 0;
        let State {
            account,
            archive,
            login,
            ..
        } = self.account.borrow_and_update().clone();
        if let Some(login) = login {
            let modules = modules.filter(|modules| modules.login.device_id == login.device_id);
            if let Some(modules) = modules {
                return Some(Present::AtWork(modules));
            }
            if !rests {
                return None;
            }
        }
        let kept = account.zip(archive).map(|(account, archive)| Kept {
            user_id: account.user_id,
            archive,
        });
        Some(kept.map_or(Present::Nothing, Present::Kept))
    }

    fn is_logged_in(&self) -> bool {
        self.account.borrow().login.is_some()
    }

    /// Waits until that can be something else; `false` when the app closes.
    async fn changed(&mut self) -> bool {
        tokio::select! {
            Ok(()) = self.account.changed() => true,
            Ok(()) = self.rest_for.changed() => true,
            changed = self.modules.changed() => changed.is_ok(),
        }
    }
}

/// The inside of [`Online::follow`].
struct Following<S, O> {
    view: View,
    /// There may be something else than `of`.
    has_changed: bool,
    of: Option<Present>,
    stream: Option<Pin<Box<S>>>,
    open: O,
}

impl<S: Stream, O: Fn(Present) -> S> Following<S, O> {
    async fn next(&mut self) -> Option<S::Item> {
        loop {
            if std::mem::take(&mut self.has_changed) {
                self.look();
            }
            let item = async {
                match &mut self.stream {
                    Some(stream) => stream.next().await,
                    None => pending().await,
                }
            };
            tokio::select! {
                biased;
                is_open = self.view.changed() => {
                    if !is_open {
                        return None;
                    }
                    self.has_changed = true;
                }
                item = item => match item {
                    Some(item) => return Some(item),
                    // One that has ended must not be asked again.
                    None => self.stream = None,
                },
            }
        }
    }

    fn look(&mut self) {
        let now = self.view.now();
        if let (Some(now), Some(of)) = (&now, &self.of)
            && now.is_the_same_as(of)
        {
            return;
        }
        // The one before lets go of what it is of first.
        self.stream = None;
        self.of = now;
        self.stream = self.of.clone().map(|present| Box::pin((self.open)(present)));
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;

    use super::*;
    use crate::account::Phase;

    #[tokio::test]
    async fn a_stream_that_has_ended_is_not_asked_again() {
        let account = watch::Sender::new(State {
            phase: Phase::SignedOut,
            reason: None,
            account: None,
            archive: None,
            login: None,
            new_phone: None,
            suspension: None,
            report_decided: None,
            is_damaged: false,
            losses: None,
        });
        // The app is open as long as this is here.
        let open_app = watch::Sender::new(None);
        let view = View {
            account: account.subscribe(),
            modules: open_app.subscribe(),
            rest_for: watch::Sender::new(0).subscribe(),
        };
        // It panics when it is asked after its end.
        let open = |_| unfold(true, |is_first| ready(is_first.then_some(((), false))));
        let mut following = Following {
            view,
            has_changed: true,
            of: None,
            stream: None,
            open,
        };
        assert!(following.next().await.is_some());
        for _ in 0..3 {
            assert!(following.next().now_or_never().is_none());
            account.send_modify(|_| {});
        }
        drop(open_app);
        assert!(following.next().await.is_none());
    }
}
