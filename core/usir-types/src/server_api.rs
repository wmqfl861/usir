// SPDX-License-Identifier: AGPL-3.0-only

//! The U社 server modules.
//!
//! Defined by WP3: a typed client for the `/_usir/client/v1` interfaces of a
//! server (C3, `contracts/http/client-*.yaml`). [`Servers`] finds a server by
//! its name, and [`ServerApi`] talks to that one. Here are the calls of
//! `client-auth.yaml`: signing up and logging in, the takeover, the second
//! verification, and the relay; those about communities, how much their
//! files take, the directory and other servers ([`communities`]); the
//! reports to the operators ([`reports`]); why the operator has suspended
//! the account, is closing one of its communities or deleted one of its
//! messages ([`standing`]); and a copy of what the server keeps about the
//! account. Declaring files follows with the module that needs it.
//! The real implementation is `usir_core::server`, the fake
//! `usir_testkit::server_api`.
//!
//! # Names
//!
//! What a key or a login service signs for a server holds the server's name.
//! It must be the one that the user chose: a server that could pass itself
//! off under another name would get signatures that log in on that other
//! server. So [`Servers::find`] fails when a server calls itself by another
//! name than the one it was asked for, and [`ServerApi::address`] has the
//! name that was asked for. The accounts that a server answers with are its
//! own, whatever it says: another one's are an answer that is not as C3 says.
//!
//! # Time
//!
//! The server gives the end of a code or a challenge as a time by its own
//! clock, and the clock of a phone can be wrong by hours. So the types here
//! say how long something counts from now on (`valid_for`), and
//! [`ServerApi::server_time`] says what time it is there.
//!
//! # Errors
//!
//! A refusal keeps the server's code from `contracts/errors/`
//! ([`UsirError::from_answer`]); each method names those that its caller has
//! to tell apart. Any of them can also fail with `Network` when there is no
//! connection, `RateLimited` (`M_LIMIT_EXCEEDED`), and `Unavailable` when the
//! server is not well, which includes an answer that is not as C3 says. The
//! methods that need a login fail with [`UsirError::no_session`] without
//! one, and with `Unauthorized` `M_UNKNOWN_TOKEN` when it has ended.
//!
//! `Debug` hides what must not get into a log: tokens, codes, addresses.

pub mod communities;
pub mod reports;
pub mod standing;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::crypto::ReauthCredential;
use crate::identity::{IdentityPublicKey, ReauthPurpose};
use crate::media::{MediaClaim, MediaDeclaration};
use crate::{CommunityRef, DeviceId, EventId, Result, RoomId, Timestamp, UserId, UsirError};

pub use communities::{
    CommunityCard, CommunityFile, CommunityMedia, CommunityPreview, DirectoryCategory, DirectoryPage, DirectoryQuery,
    ListingRefusal, ListingState, ListingStatus, MediaUsage, MemberUsage, NewCommunity, Reachability, Usage,
};
pub use reports::{
    DirectMessage, Evidence, EvidenceResult, NewReport, OperatorKind, OwnReport, OwnReports, ReportDecision,
    ReportOperator, ReportOutcome, ReportReceipt, ReportTarget,
};
pub use standing::{Closing, Deletion, Removal, Standing, Suspension};

/// Client codes of [`Servers`], never sent by a server.
pub mod codes {
    /// Something answers at that name, and it is not a server that this app
    /// can use: no U社 server, or one whose answers this version cannot
    /// read.
    pub const SERVER_UNSUPPORTED: &str = "USIR_LOGIN_SERVER_UNSUPPORTED";
    /// The server calls itself by another name than the one it was asked
    /// for: its operator has made a mistake, or it wants to pass for another
    /// server.
    pub const SERVER_MISMATCH: &str = "USIR_LOGIN_SERVER_MISMATCH";

    /// Every code of this module.
    pub const ALL: &[&str] = &[SERVER_UNSUPPORTED, SERVER_MISMATCH];
}

/// Where a server is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerAddress {
    /// Its name, in lower case: what the IDs of its accounts end with, and
    /// what goes into the signatures of a login and into the nonce of one
    /// with Google or Apple. The one that the app looked for, never what the
    /// server says about itself: otherwise a server could have a login made
    /// for another one.
    pub name: String,
    /// The address of its interfaces, for example `https://chat.example.org`,
    /// without a slash at the end. For a [`crate::MatrixGateway`] as well.
    pub url: String,
}

/// Finds servers.
#[async_trait]
pub trait Servers: Send + Sync {
    /// The server called `name`: looks up where it is, over HTTPS only, asks
    /// it for what it says about itself, and makes sure that this is its
    /// name. `name` as a user types it; capitals and white space around it do
    /// not matter.
    ///
    /// Fails with `InvalidInput` when `name` is no server name, such as the
    /// address of a web page; with `Network` when nothing answers there; and
    /// with [`codes::SERVER_UNSUPPORTED`] (`Unsupported`) and
    /// [`codes::SERVER_MISMATCH`] (`Conflict`).
    async fn find(&self, name: &str) -> Result<FoundServer>;

    /// The server at `address`, which [`Self::find`] gave before the app was
    /// closed, without asking anybody. `access_token` is the one of the
    /// account that is logged in there, `None` without one.
    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi>;
}

/// A server that [`Servers::find`] found.
#[derive(Clone)]
pub struct FoundServer {
    /// What it says about itself.
    pub info: ServerInfo,
    /// The server, without a login.
    pub api: Arc<dyn ServerApi>,
}

/// The `/_usir/client/v1` interfaces of one server.
///
/// New methods get a default implementation that answers `Unsupported`
/// ([`crate::error::codes::UNSUPPORTED`]), so that the test doubles of other
/// work packages keep compiling. The real client and the fake implement
/// every method, which the conformance suite in `usir-testkit` checks.
#[async_trait]
pub trait ServerApi: Send + Sync {
    /// Which server this is.
    fn address(&self) -> &ServerAddress;

    /// What time it is on the server now, going by the last answer that this
    /// phone had from it; `None` before the first one. To tell a phone whose
    /// clock is wrong: what a key signs for a login counts only within ten
    /// minutes of the server's time, and two phones in a direct chat go by it
    /// when their clocks do not agree ([`Moment`](crate::Moment)).
    fn server_time(&self) -> Option<Timestamp>;

    /// What the server says about itself, for everybody. Fails with
    /// [`codes::SERVER_MISMATCH`] when it calls itself by another name now.
    async fn server_info(&self) -> Result<ServerInfo> {
        Err(UsirError::unsupported("server_info"))
    }

    /// A puzzle that keeps programs from signing up in masses. Everybody
    /// solves one before a code is sent to them, and so does whoever makes a
    /// new account in another way.
    ///
    /// Fails with `USIR_AUTH_METHOD_DISABLED` when the server cannot do
    /// `method` at all, and with [`codes::SERVER_UNSUPPORTED`] when the puzzle
    /// is of another kind than [`Challenge`], or harder than a phone should
    /// take on ([`Challenge::MAX_MEMORY_KIB`]).
    async fn challenge(&self, method: LoginMethod) -> Result<Challenge> {
        let _ = method;
        Err(UsirError::unsupported("challenge"))
    }

    /// Sends a code of six digits to `to`. The answer is the same whether or
    /// not that address has an account. `answer` is for a challenge of the
    /// method that `to` belongs to; it is used up. `invite_code` is only for
    /// a new account, on a server that asks for one.
    ///
    /// Fails with `USIR_AUTH_METHOD_DISABLED`,
    /// `USIR_AUTH_INVITE_CODE_INVALID`, `USIR_AUTH_CHALLENGE_REQUIRED`,
    /// `USIR_AUTH_CHALLENGE_INVALID`, `USIR_AUTH_DELIVERY_LIMIT_EXCEEDED`
    /// and `USIR_AUTH_DELIVERY_FAILED`; and with `InvalidInput`
    /// `M_INVALID_PARAM` for an address that nothing can be sent to.
    async fn send_code(
        &self,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
        invite_code: Option<&str>,
    ) -> Result<CodeSent> {
        let _ = (to, answer, invite_code);
        Err(UsirError::unsupported("send_code"))
    }

    /// Logs in with the `code` that `session` stands for, or signs up.
    /// `login_guard` is the login passphrase of the account, once this
    /// failed with `USIR_AUTH_LOGIN_GUARD_REQUIRED`: that does not use the
    /// code up.
    ///
    /// Fails with `USIR_AUTH_CODE_INVALID` (`attempts_left`),
    /// `USIR_AUTH_CODE_EXPIRED`, `USIR_AUTH_LOGIN_GUARD_REQUIRED`,
    /// `USIR_AUTH_LOGIN_GUARD_INVALID`, and `M_USER_DEACTIVATED`; for a new
    /// account also with `USIR_AUTH_METHOD_DISABLED`,
    /// `USIR_AUTH_INVITE_CODE_REQUIRED` and `USIR_AUTH_INVITE_CODE_INVALID`.
    async fn verify_code(&self, session: &CodeSession, code: &str, login_guard: Option<&str>) -> Result<LoginResult> {
        let _ = (session, code, login_guard);
        Err(UsirError::unsupported("verify_code"))
    }

    /// What binds a login with `service` to this server. The app makes the
    /// nonce for the service from it (`contracts/formats/oidc-nonce.md`).
    ///
    /// Fails with `USIR_AUTH_METHOD_DISABLED`.
    async fn service_nonce(&self, service: LoginService) -> Result<ServiceNonce> {
        let _ = service;
        Err(UsirError::unsupported("service_nonce"))
    }

    /// Logs in with a Google or an Apple account, or signs up.
    ///
    /// Fails with `USIR_AUTH_OIDC_TOKEN_INVALID`,
    /// `USIR_AUTH_OIDC_NONCE_MISMATCH` and `M_USER_DEACTIVATED`; for a new
    /// account also with `USIR_AUTH_METHOD_DISABLED`,
    /// `USIR_AUTH_CHALLENGE_REQUIRED`, `USIR_AUTH_CHALLENGE_INVALID`,
    /// `USIR_AUTH_INVITE_CODE_REQUIRED` and `USIR_AUTH_INVITE_CODE_INVALID`.
    /// These leave the token and its nonce usable, so the same login can be
    /// sent again with what was missing.
    async fn log_in_with_service(&self, login: &ServiceLogin) -> Result<LoginResult> {
        let _ = login;
        Err(UsirError::unsupported("log_in_with_service"))
    }

    /// A challenge for the key of a key identity to sign; it counts once.
    /// `user_id` is the account to log in to, if it is known.
    ///
    /// Fails with `USIR_AUTH_METHOD_DISABLED`.
    async fn key_challenge(&self, user_id: Option<&UserId>) -> Result<KeyChallenge> {
        let _ = user_id;
        Err(UsirError::unsupported("key_challenge"))
    }

    /// Logs in to a key identity, or signs up unless `login.login_only`.
    ///
    /// Fails with `USIR_AUTH_KEY_SIGNATURE_INVALID`,
    /// `USIR_AUTH_KEY_SUPERSEDED`, `USIR_AUTH_KEY_NOT_REGISTERED` (with
    /// `login_only`) and `M_USER_DEACTIVATED`. For a new account also with
    /// `USIR_AUTH_METHOD_DISABLED`, `USIR_AUTH_CHALLENGE_REQUIRED`,
    /// `USIR_AUTH_CHALLENGE_INVALID`, `USIR_AUTH_INVITE_CODE_REQUIRED` and
    /// `USIR_AUTH_INVITE_CODE_INVALID`. The server looks at these before it
    /// uses the signature up, so the same one can be sent again with what
    /// was missing or wrong.
    async fn verify_key(&self, login: &KeyLogin) -> Result<LoginResult> {
        let _ = login;
        Err(UsirError::unsupported("verify_key"))
    }

    /// Replaces the key of the key identity that is logged in here. `proof`
    /// is what [`crate::IdentityProvider`] signed for it
    /// (`contracts/formats/identity.md`); it goes out as it is. Every other
    /// device of the account is logged out by it.
    ///
    /// Fails with `USIR_AUTH_KEY_ROTATION_INVALID`,
    /// `USIR_AUTH_KEY_ROTATION_CONFLICT` (also for one that went through
    /// before) and `USIR_AUTH_KEY_CHAIN_FULL`. Needs a login.
    async fn rotate_key(&self, proof: &Value) -> Result<()> {
        let _ = proof;
        Err(UsirError::unsupported("rotate_key"))
    }

    /// Starts a second verification of `user_id` with a code to `to`, the
    /// address that the account logs in with. The answer is the same for
    /// every address: whether it is that one, [`Self::verify_reauth`] says.
    ///
    /// Fails like [`Self::send_code`].
    async fn start_code_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
    ) -> Result<CodeSent> {
        let _ = (scope, user_id, to, answer);
        Err(UsirError::unsupported("start_code_reauth"))
    }

    /// Starts a second verification of `user_id` by a signature, of the
    /// account's key or of a login service.
    ///
    /// Fails with `USIR_AUTH_METHOD_DISABLED`, and with `InvalidInput`
    /// `M_INVALID_PARAM` for [`ReauthScope::LoginGuard`]: only accounts with
    /// an address have a login passphrase.
    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        signer: ReauthSigner,
    ) -> Result<ReauthStarted> {
        let _ = (scope, user_id, signer);
        Err(UsirError::unsupported("start_signed_reauth"))
    }

    /// Ends a second verification: the credential for what it was started
    /// for.
    ///
    /// Fails with `USIR_AUTH_REAUTH_WRONG_ACCOUNT` when the address or the
    /// Google or Apple account is not that of the account, which ends the
    /// verification; and with `M_USER_DEACTIVATED`. With a code like
    /// [`Self::verify_code`], where only [`ReauthScope::Deactivate`] asks for
    /// the login passphrase; with a login service with
    /// `USIR_AUTH_OIDC_TOKEN_INVALID` and `USIR_AUTH_OIDC_NONCE_MISMATCH`;
    /// with a key with `USIR_AUTH_KEY_SIGNATURE_INVALID` and
    /// `USIR_AUTH_KEY_SUPERSEDED`.
    async fn verify_reauth(&self, proof: &ReauthProof) -> Result<Reauthenticated> {
        let _ = proof;
        Err(UsirError::unsupported("verify_reauth"))
    }

    /// The takeover of the account that is under way: this device is logging
    /// in, or another one is. It is over at once when the new device logs
    /// out. Needs a login.
    async fn takeover(&self) -> Result<Option<Takeover>> {
        Err(UsirError::unsupported("takeover"))
    }

    /// The new device says that it is still at it, and gets more time.
    ///
    /// Fails with `USIR_AUTH_TAKEOVER_NOT_FOUND` when this device is not
    /// taking the account over, or not any more. Needs a login.
    async fn keep_takeover(&self) -> Result<Takeover> {
        Err(UsirError::unsupported("keep_takeover"))
    }

    /// The new device has the account now; every other one is logged out.
    ///
    /// Fails like [`Self::keep_takeover`]. Needs a login.
    async fn complete_takeover(&self) -> Result<()> {
        Err(UsirError::unsupported("complete_takeover"))
    }

    /// Deletes the account that `credential` is for, for good
    /// ([`ReauthScope::Deactivate`]).
    ///
    /// Fails with `USIR_AUTH_OWNS_COMMUNITIES` (`count`), which does not use
    /// the credential up, and with `USIR_AUTH_REAUTH_INVALID`.
    async fn deactivate(&self, credential: &ReauthCredential) -> Result<()> {
        let _ = credential;
        Err(UsirError::unsupported("deactivate"))
    }

    /// The login passphrase of the account. Needs a login.
    async fn login_guard(&self) -> Result<LoginGuard> {
        Err(UsirError::unsupported("login_guard"))
    }

    /// Sets or changes the login passphrase. Every other device of the
    /// account is logged out by it, and a takeover ends. Changing one needs
    /// the `credential` of a second verification
    /// ([`ReauthScope::LoginGuard`]).
    ///
    /// Fails with `M_WEAK_PASSWORD`, with `M_FORBIDDEN` for an account that
    /// logs in without codes, and with `USIR_AUTH_REAUTH_INVALID` when one
    /// is set and the credential is missing or not right. Needs a login.
    async fn set_login_guard(&self, passphrase: &str, credential: Option<&ReauthCredential>) -> Result<()> {
        let _ = (passphrase, credential);
        Err(UsirError::unsupported("set_login_guard"))
    }

    /// Takes the login passphrase away; nothing happens without one.
    ///
    /// Fails with `USIR_AUTH_REAUTH_INVALID`. Needs a login.
    async fn remove_login_guard(&self, credential: &ReauthCredential) -> Result<()> {
        let _ = credential;
        Err(UsirError::unsupported("remove_login_guard"))
    }

    /// Credentials for the relay of the account's server, for a while.
    ///
    /// Fails with `NotFound` `USIR_RELAY_UNAVAILABLE` when the server has
    /// none, with `USIR_RELAY_QUOTA_EXCEEDED` when the account has used it up
    /// for today, not to ask again before `retry_after_ms`, and with
    /// `USIR_USAGE_LIMIT_EXCEEDED`. Needs a login.
    async fn relay_credentials(&self) -> Result<RelayCredentials> {
        Err(UsirError::unsupported("relay_credentials"))
    }

    /// What `community` shows to somebody who is not in it, as for its link.
    /// When it was created on another server, this one asks that one.
    ///
    /// Fails with `USIR_COMMUNITY_NOT_FOUND`, `USIR_COMMUNITY_DISSOLVED`,
    /// `USIR_COMMUNITY_REMOTE_UNREACHABLE` when the community's server does
    /// not answer, and with `USIR_GOVERNANCE_SERVER_BLOCKED` and
    /// `USIR_GOVERNANCE_COMMUNITY_BLOCKED` when this server does not deal
    /// with that one or with the community. Needs a login.
    async fn preview_community(&self, community: &CommunityRef) -> Result<CommunityPreview> {
        let _ = community;
        Err(UsirError::unsupported("preview_community"))
    }

    /// Creates a community on this server with the account as its owner. The
    /// account is in it afterwards, and it has a chat channel, the
    /// announcements and the group files.
    ///
    /// Whoever gets no answer (`Network`), or only one of what stands before
    /// the server (`Unavailable`), does not know whether there is a community
    /// now, and asks once more with the same `request_id`: when one came of
    /// the first request, the answer is that one, for at least 24 hours and
    /// whatever `new` says by then. So the ID is made when the user sets out
    /// to create a community, at random, and kept until the server has
    /// created it or refused to: 1 to 64 visible ASCII characters.
    ///
    /// Fails with `USIR_COMMUNITY_LIMIT_EXCEEDED`, whose `limit` is
    /// `owned_communities`, `joined_communities` or `retention_days` (`max`);
    /// with `USIR_USAGE_LIMIT_EXCEEDED`; with `InvalidInput`
    /// `M_INVALID_PARAM` when something in `new` is not as it says there; and
    /// with `RateLimited` while another community of the account is being
    /// created. Needs a login.
    async fn create_community(&self, new: &NewCommunity, request_id: &str) -> Result<CommunityRef> {
        let _ = (new, request_id);
        Err(UsirError::unsupported("create_community"))
    }

    /// The interest categories of the directory, at most an hour old.
    ///
    /// Fails with `USIR_DIRECTORY_UNAVAILABLE` when this server has no
    /// directory ([`ServerInfo::directory`]) or could never reach it. Needs a
    /// login.
    async fn directory_categories(&self) -> Result<Vec<DirectoryCategory>> {
        Err(UsirError::unsupported("directory_categories"))
    }

    /// Looks for communities in the directory. This server asks it, without
    /// saying for whom.
    ///
    /// Fails with `USIR_DIRECTORY_UNAVAILABLE` when it does not answer or
    /// this server has none, and with `InvalidInput` `M_INVALID_PARAM` for a
    /// query that is not as [`DirectoryQuery`] says or whose cursor does not
    /// count any more. Needs a login.
    async fn search_directory(&self, query: &DirectoryQuery) -> Result<DirectoryPage> {
        let _ = query;
        Err(UsirError::unsupported("search_directory"))
    }

    /// What the directory made of the community of this server whose space is
    /// `space_id`, as this server knows it: it does not wait for the
    /// directory. When the last answer is more than ten minutes old, it asks
    /// the directory again meanwhile, and gives what comes back to whoever
    /// asks some seconds later.
    ///
    /// Fails with `M_FORBIDDEN` for everybody but the owner, whatever the
    /// room is, and with `USIR_DIRECTORY_UNAVAILABLE` when this server has
    /// no directory ([`ServerInfo::directory`]). Needs a login.
    async fn listing_status(&self, space_id: &RoomId) -> Result<ListingStatus> {
        let _ = space_id;
        Err(UsirError::unsupported("listing_status"))
    }

    /// Says what the account is about to upload, so that the server checks its
    /// limits and sets the space aside ([`crate::media`]). Saying the same
    /// about an address again gives the same claim. Needs a login.
    ///
    /// Fails
    /// - with `USIR_MEDIA_TOO_LARGE` and `max_bytes` when the server takes no
    ///   file that large;
    /// - with `USIR_MEDIA_QUOTA_EXCEEDED`, `scope`, `limit_bytes` and
    ///   `used_bytes` when there is no room for it;
    /// - with `USIR_MEDIA_NOT_ALLOWED` when the account may not put it there;
    /// - with `USIR_USAGE_LIMIT_EXCEEDED` when the server lets the account
    ///   upload nothing more;
    /// - with `USIR_MEDIA_ADDRESS_INVALID` when the address is not reserved
    ///   for the account (any more), or something is there.
    async fn declare_media(&self, declaration: &MediaDeclaration) -> Result<MediaClaim> {
        let _ = declaration;
        Err(UsirError::unsupported("declare_media"))
    }

    /// Says which event of the account shows the file of the claim
    /// `claim_id`: the message, the state event with a community's picture, or
    /// the account's own membership of the space with its picture there.
    /// `None` for the picture of the global profile, which has to show it by
    /// now. From then on the file goes when its event is deleted; one event
    /// can show several. Confirming the same again changes nothing. Needs a
    /// login.
    ///
    /// Fails with `USIR_MEDIA_CLAIM_EXPIRED` when it comes too late and with
    /// `USIR_MEDIA_CLAIM_NOT_FOUND` when there is no such claim: the server
    /// has deleted the file. Fails with `InvalidInput` `M_INVALID_PARAM` when
    /// the event is not one that can show it, or the server has nothing of
    /// that event yet.
    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        let _ = (claim_id, shown_by);
        Err(UsirError::unsupported("confirm_media"))
    }

    /// Gives up the claim `claim_id`, and has the server delete its file: for
    /// what nobody sent in the end, and for a picture that another one took
    /// the place of. A file in a message goes with the message. Needs a login.
    ///
    /// Fails with `USIR_MEDIA_CLAIM_NOT_FOUND` when there is no such claim, as
    /// when it was given up before.
    async fn release_media(&self, claim_id: &str) -> Result<()> {
        let _ = claim_id;
        Err(UsirError::unsupported("release_media"))
    }

    /// How much the files of the account take on this server, and those in
    /// `community`. Needs a login.
    async fn media_usage(&self, community: Option<&CommunityRef>) -> Result<MediaUsage> {
        let _ = community;
        Err(UsirError::unsupported("media_usage"))
    }

    /// The files that this server keeps for `community`, a page at a time,
    /// and how much those of each account take. `cursor` is
    /// [`CommunityMedia::next_cursor`] of the page before.
    ///
    /// Fails with `M_FORBIDDEN` for everybody but the owner and the admins.
    /// Needs a login.
    async fn community_media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        let _ = (community, cursor);
        Err(UsirError::unsupported("community_media"))
    }

    /// Whether this server could reach the one called `server_name` lately:
    /// it tries at most once a minute, and an answer can take as long as
    /// such a try.
    ///
    /// Fails with `USIR_GOVERNANCE_SERVER_BLOCKED` when this server does not
    /// deal with that one. Needs a login.
    async fn server_reachability(&self, server_name: &str) -> Result<Reachability> {
        let _ = server_name;
        Err(UsirError::unsupported("server_reachability"))
    }

    /// The operators who would get a report of `target`, for the user to see
    /// before it goes: this server's first; `forward` as in
    /// [`NewReport::forward`]. Hands nothing in. When this server does not
    /// know yet whether it deals with the other one, it asks that one first,
    /// so this can take as long as a join there.
    ///
    /// Fails with `USIR_GOVERNANCE_TARGET_INVALID` when the account cannot
    /// report `target`: no such community on that server, or no direct chat
    /// of the two accounts; and with `M_USER_SUSPENDED` for an account that
    /// the operator suspended. Needs a login.
    async fn report_operators(&self, target: &ReportTarget, forward: bool) -> Result<Vec<ReportOperator>> {
        let _ = (target, forward);
        Err(UsirError::unsupported("report_operators"))
    }

    /// Hands a report in: this server checks the messages against its own
    /// copies, and passes the report on. A message that does not stand the
    /// check does not keep the report from being taken
    /// ([`ReportReceipt::evidence`]).
    ///
    /// Whoever gets no answer (`Network`), or only one of what stands before
    /// the server (`Unavailable`), does not know whether it was taken;
    /// handing it in again can make it two.
    ///
    /// Fails like [`Self::report_operators`]; with
    /// `USIR_GOVERNANCE_EVIDENCE_INVALID` for a message that is not of
    /// `target` or that the account sent itself; with `InvalidInput`
    /// `M_INVALID_PARAM` when something in `report` is not as it says there;
    /// and with `RateLimited` after as many reports in a day as the operator
    /// allows, 20 unless they changed it.
    async fn submit_report(&self, report: &NewReport) -> Result<ReportReceipt> {
        let _ = report;
        Err(UsirError::unsupported("submit_report"))
    }

    /// The reports that this account handed in, a page at a time, and what
    /// the operator of this server decided about each; what the others
    /// decided, nobody here learns. `cursor` is [`OwnReports::next_cursor`]
    /// of the page before. `None` from a server that is too old to tell.
    ///
    /// The server forgets who handed a report in some time after it was
    /// decided, 90 days unless the operator changed it, and from then on the
    /// report is not among them. A suspended account may ask as well. Needs
    /// a login.
    async fn own_reports(&self, cursor: Option<&str>) -> Result<Option<OwnReports>> {
        let _ = cursor;
        Err(UsirError::unsupported("own_reports"))
    }

    /// Whether the operator of this server has suspended the account, what
    /// they say about it, and when they last decided about a report that it
    /// handed in. From a server that is too old to tell as if there were
    /// neither. Never says who reported the account. A suspended account may
    /// ask as well. Needs a login.
    async fn standing(&self) -> Result<Standing> {
        Err(UsirError::unsupported("standing"))
    }

    /// What the operator of this server tells the account about closing its
    /// community whose space is `space_id`. `None` while nobody is closing
    /// it, when it belongs to another account, and from a server that is too
    /// old to tell. Never says who reported it. A suspended account may ask
    /// as well. Needs a login.
    async fn closing(&self, space_id: &RoomId) -> Result<Option<Closing>> {
        let _ = space_id;
        Err(UsirError::unsupported("closing"))
    }

    /// What the operator of this server tells the account about deleting its
    /// message `event_id` in the channel `room_id`. `None` when no operator
    /// deleted it, when somebody else sent it, and from a server that is too
    /// old to tell. Only the server of the community knows: about a channel
    /// of another one this one says nothing. Never says who reported the
    /// message. A suspended account may ask as well. Needs a login.
    async fn deletion(&self, room_id: &RoomId, event_id: &EventId) -> Result<Option<Deletion>> {
        let _ = (room_id, event_id);
        Err(UsirError::unsupported("deletion"))
    }

    /// What this server keeps about the account, for whoever it belongs to, a
    /// page at a time. `cursor` is [`OwnDataPage::next_cursor`] of the page
    /// before. `None` from a server that is too old to tell.
    ///
    /// An account can begin only a few times an hour (`M_LIMIT_EXCEEDED`). A
    /// suspended one may ask as well. Needs a login.
    async fn own_data(&self, cursor: Option<&str>) -> Result<Option<OwnDataPage>> {
        let _ = cursor;
        Err(UsirError::unsupported("own_data"))
    }
}

/// A way of signing up and logging in. An account has the one it signed up
/// with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    /// A code sent to an email address.
    Email,
    /// A code sent to a phone number.
    Phone,
    /// A Google account.
    Google,
    /// An Apple account.
    Apple,
    /// A key identity.
    Key,
}

impl LoginMethod {
    /// Every method, in the order of C3.
    pub const ALL: [Self; 5] = [Self::Email, Self::Phone, Self::Google, Self::Apple, Self::Key];

    /// The name in C3.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Google => "google",
            Self::Apple => "apple",
            Self::Key => "key",
        }
    }

    /// The method of a C3 name; `None` for one that this version does not
    /// know, which the app cannot offer.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == name)
    }
}

/// A login service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginService {
    /// Google.
    Google,
    /// Apple.
    Apple,
}

impl From<LoginService> for LoginMethod {
    fn from(service: LoginService) -> Self {
        match service {
            LoginService::Google => Self::Google,
            LoginService::Apple => Self::Apple,
        }
    }
}

/// Where a code goes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CodeAddress {
    /// An email address.
    Email(String),
    /// A phone number in E.164 form: `+` and the digits, nothing else.
    Phone(String),
}

impl CodeAddress {
    /// The login method that this address belongs to.
    pub fn method(&self) -> LoginMethod {
        match self {
            Self::Email(_) => LoginMethod::Email,
            Self::Phone(_) => LoginMethod::Phone,
        }
    }

    /// The address itself. Never log it.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Email(address) | Self::Phone(address) => address,
        }
    }
}

impl fmt::Debug for CodeAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeAddress::{:?}(<hidden>)", self.method())
    }
}

/// What a server says about itself. What it leaves out is `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    /// Its name, which is the one of [`ServerApi::address`].
    pub server_name: String,
    /// The version of its modules, to show.
    pub version: String,
    /// The ways to sign up.
    pub sign_up_methods: Vec<LoginMethod>,
    /// The ways to log in, those to sign up included.
    pub login_methods: Vec<LoginMethod>,
    /// A new account needs an invite code.
    pub invite_code_required: bool,
    /// How long it keeps messages.
    pub retention: ServerRetention,
    /// How much an account and a community may have.
    pub limits: ServerLimits,
    /// Whether it has a relay.
    pub relay_available: bool,
    /// The largest file that goes through the relay, in bytes.
    pub relay_max_file_bytes: Option<u64>,
    /// Whether it passes requests on to the directory of communities.
    pub directory: bool,
    /// What its operator announces, the newest first.
    pub announcements: Vec<Announcement>,
    /// How to reach its operator.
    #[serde(default)]
    pub contact: OperatorContact,
}

/// How long a server keeps messages, in days (`retention` in C3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRetention {
    /// Messages of direct chats that went through it.
    pub dm_days: Option<u32>,
    /// Chat channels of a new community.
    pub community_days_default: Option<u32>,
    /// The least that a community can have.
    pub community_days_min: Option<u32>,
    /// The most that a community can have.
    pub community_days_max: Option<u32>,
}

/// How much an account and a community may have on a server (`limits` in
/// C3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerLimits {
    /// Communities that one account may own.
    pub owned_communities: Option<u32>,
    /// Communities that one account may be in, those of other servers
    /// included.
    pub joined_communities: Option<u32>,
    /// Members of one community.
    pub members: Option<u32>,
    /// Channels of one community.
    pub channels: Option<u32>,
    /// The size of one file, in bytes.
    #[serde(default)]
    pub file_bytes: Option<u64>,
}

/// How to reach the operator of a server, as the operator wrote it
/// (`contact` in C3). Nobody has checked whose these are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperatorContact {
    /// An email address.
    pub email: Option<String>,
    /// A web page: an `https://` address without a user name.
    pub page: Option<String>,
}

/// An announcement of a server's operator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// Stays the same when the operator changes the announcement.
    pub id: String,
    /// When it was published or last changed.
    pub updated: Timestamp,
    /// The title, if it has one.
    pub title: Option<String>,
    /// The text: plain, with line breaks.
    pub body: String,
    /// Its language, a BCP 47 tag, if the operator gave it.
    pub language: Option<String>,
}

/// A puzzle (C3 `Challenge`): some bytes with which Argon2id gives a hash
/// that starts with `difficulty` zero bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    /// For the answer.
    pub challenge_id: String,
    /// The memory that each try takes, in KiB.
    pub memory_kib: u32,
    /// The passes over that memory.
    pub iterations: u32,
    /// The salt.
    pub salt: [u8; 16],
    /// How many bits have to be zero. A try succeeds with a probability of
    /// one in two to the power of this.
    pub difficulty: u32,
    /// How long an answer counts.
    pub valid_for: Duration,
}

impl Challenge {
    /// The most memory that a try may take. As the other two, it is what the
    /// operator of a server can set at most; more would be an attack on the
    /// phone.
    pub const MAX_MEMORY_KIB: u32 = 256 * 1024;
    /// The most passes.
    pub const MAX_ITERATIONS: u32 = 16;
    /// The most zero bits.
    pub const MAX_DIFFICULTY: u32 = 24;

    /// Whether a phone takes the puzzle on.
    pub fn is_bearable(&self) -> bool {
        (8..=Self::MAX_MEMORY_KIB).contains(&self.memory_kib)
            && (1..=Self::MAX_ITERATIONS).contains(&self.iterations)
            && self.difficulty <= Self::MAX_DIFFICULTY
    }
}

/// The answer to a [`Challenge`], right or wrong; it counts once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeAnswer {
    /// Of the challenge.
    pub challenge_id: String,
    /// What solves it, 1 to 64 bytes.
    pub solution: Vec<u8>,
}

/// A code is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSent {
    /// What to verify the code with.
    pub session: CodeSession,
    /// How long the code counts.
    pub valid_for: Duration,
    /// How long to wait before the next one to the same address.
    pub resend_after: Duration,
}

/// The code of a [`CodeSent`], without the code: with this and the digits
/// that arrived somebody shows that the address is theirs.
#[derive(Clone, PartialEq, Eq)]
pub struct CodeSession {
    /// How the code was sent.
    pub method: LoginMethod,
    /// The server's name for it.
    pub id: String,
}

impl fmt::Debug for CodeSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeSession({:?}, <hidden>)", self.method)
    }
}

/// What every login ends with: the login token for
/// [`crate::MatrixGateway::login_with_token`], with which the device is
/// created. Nothing has happened on the account before that, so a caller can
/// still stop here.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginResult {
    /// The login token; it counts once.
    pub login_token: String,
    /// The account.
    pub user_id: UserId,
    /// The device to log in as.
    pub device_id: DeviceId,
    /// The account was made just now.
    pub new_account: bool,
    /// The account is on another device, and logging in starts to take it
    /// over from there.
    pub takeover_required: bool,
    /// How long the login token counts.
    pub valid_for: Duration,
}

impl fmt::Debug for LoginResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginResult")
            .field("login_token", &"<hidden>")
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("new_account", &self.new_account)
            .field("takeover_required", &self.takeover_required)
            .field("valid_for", &self.valid_for)
            .finish()
    }
}

/// What a server gives for a login with a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceNonce {
    /// The server's nonce, for the login with this service only.
    pub server_nonce: [u8; 32],
    /// How long it counts.
    pub valid_for: Duration,
}

/// A login with a Google or an Apple account.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceLogin {
    /// Which of the two.
    pub service: LoginService,
    /// The identity token that the service gave.
    pub id_token: String,
    /// Of the [`ServiceNonce`] that the nonce in the token was made from.
    pub server_nonce: [u8; 32],
    /// For a new account.
    pub answer: Option<ChallengeAnswer>,
    /// For a new account, on a server that asks for one.
    pub invite_code: Option<String>,
}

impl fmt::Debug for ServiceLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceLogin")
            .field("service", &self.service)
            .field("id_token", &"<hidden>")
            .field("answer", &self.answer.is_some())
            .field("invite_code", &self.invite_code.is_some())
            .finish()
    }
}

/// A challenge for the key of a key identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyChallenge {
    /// What to sign ([`crate::IdentityProvider::sign_key_login`]).
    pub challenge: [u8; 32],
    /// How long the signature counts.
    pub valid_for: Duration,
}

/// A login with the key of a key identity. `Debug` hides what lets somebody
/// in.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyLogin {
    /// The key: the first one of the identity for a new account, the one it
    /// has now for a login.
    pub public_key: IdentityPublicKey,
    /// The account to log in to. Without it the server looks for the account
    /// that has the key, and makes a new one when none has had it.
    pub user_id: Option<UserId>,
    /// What the key signed for a [`KeyChallenge`]
    /// (`contracts/formats/key-login.schema.json`); it goes out as it is.
    pub signature: Value,
    /// Never make a new account: `USIR_AUTH_KEY_NOT_REGISTERED` instead.
    pub login_only: bool,
    /// For a new account.
    pub answer: Option<ChallengeAnswer>,
    /// For a new account, on a server that asks for one.
    pub invite_code: Option<String>,
}

impl fmt::Debug for KeyLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyLogin")
            .field("public_key", &self.public_key)
            .field("user_id", &self.user_id)
            .field("signature", &"<hidden>")
            .field("login_only", &self.login_only)
            .field("answer", &self.answer.is_some())
            .field("invite_code", &self.invite_code.is_some())
            .finish()
    }
}

/// What a second verification is for (C3 `purpose`). Its credential counts
/// for nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReauthScope {
    /// Matrix's user-interactive authentication, with which the server
    /// guards removing a device and resetting cross-signing.
    MatrixUia {
        /// The session that the server's refusal named.
        session: String,
    },
    /// Deleting the account.
    Deactivate,
    /// Changing or removing the login passphrase.
    LoginGuard,
}

impl ReauthScope {
    /// The name in C3.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MatrixUia { .. } => ReauthPurpose::MatrixUia.as_str(),
            Self::Deactivate => ReauthPurpose::Deactivate.as_str(),
            Self::LoginGuard => "login_guard",
        }
    }

    /// What the key of a key identity signs that this is for; `None` for the
    /// login passphrase, which such an account does not have.
    pub fn purpose(&self) -> Option<ReauthPurpose> {
        match self {
            Self::MatrixUia { .. } => Some(ReauthPurpose::MatrixUia),
            Self::Deactivate => Some(ReauthPurpose::Deactivate),
            Self::LoginGuard => None,
        }
    }
}

/// Who signs in a second verification without a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReauthSigner {
    /// The key of the key identity.
    Key,
    /// A login service.
    Service(LoginService),
}

impl From<ReauthSigner> for LoginMethod {
    fn from(signer: ReauthSigner) -> Self {
        match signer {
            ReauthSigner::Key => Self::Key,
            ReauthSigner::Service(service) => service.into(),
        }
    }
}

/// A second verification by a signature has started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReauthStarted {
    /// What to sign ([`crate::IdentityProvider::sign_key_reauth`]), or what
    /// the nonce for the login service is made from
    /// (`contracts/formats/oidc-nonce.md`).
    pub reauth_id: [u8; 32],
    /// How long the signature counts.
    pub valid_for: Duration,
}

/// What ends a second verification.
#[derive(Clone, PartialEq, Eq)]
pub enum ReauthProof {
    /// The code that arrived.
    Code {
        /// Of [`ServerApi::start_code_reauth`].
        session: CodeSession,
        /// The six digits.
        code: String,
        /// The login passphrase, as with [`ServerApi::verify_code`].
        login_guard: Option<String>,
    },
    /// The identity token of the login service.
    Service {
        /// Of [`ServerApi::start_signed_reauth`].
        reauth_id: [u8; 32],
        /// The token.
        id_token: String,
    },
    /// The signature of the account's key
    /// (`contracts/formats/key-reauth.schema.json`); it goes out as it is.
    Key {
        /// Of [`ServerApi::start_signed_reauth`].
        reauth_id: [u8; 32],
        /// The signature.
        signature: Value,
    },
}

impl fmt::Debug for ReauthProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Code { .. } => "ReauthProof::Code(<hidden>)",
            Self::Service { .. } => "ReauthProof::Service(<hidden>)",
            Self::Key { .. } => "ReauthProof::Key(<hidden>)",
        })
    }
}

/// The user has shown that the account is theirs.
#[derive(Debug)]
pub struct Reauthenticated {
    /// The account.
    pub user_id: UserId,
    /// What the operation is done with, once.
    pub credential: ReauthCredential,
    /// How long the credential counts.
    pub valid_for: Duration,
}

/// A takeover that is under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Takeover {
    /// The device that is taking the account over.
    pub new_device: DeviceId,
    /// How long it has, unless it asks for more time.
    pub valid_for: Duration,
}

/// The login passphrase of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginGuard {
    /// Whether the account can have one: it logs in with codes.
    pub available: bool,
    /// Whether it has one.
    pub enabled: bool,
    /// When it was set or last changed.
    pub set: Option<Timestamp>,
    /// How often somebody had a right code and a wrong passphrase since the
    /// last right one.
    pub wrong_attempts: u32,
    /// The last time of these.
    pub last_wrong: Option<Timestamp>,
}

/// Credentials for a relay (TURN).
#[derive(Clone, PartialEq, Eq)]
pub struct RelayCredentials {
    /// The addresses of the relay, such as
    /// `turn:turn.example.org:3478?transport=udp`, in the order to try them.
    /// The first that works does for all: each address in use holds a port of
    /// the relay until the connection ends, and both the account and the
    /// server have only so many (ADR 0021).
    pub uris: Vec<String>,
    /// The user name.
    pub username: String,
    /// The password.
    pub password: String,
    /// How long they count.
    pub valid_for: Duration,
    /// The largest file that the relay passes on, in bytes.
    pub max_file_bytes: u64,
}

impl fmt::Debug for RelayCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelayCredentials")
            .field("uris", &self.uris.len())
            .field("password", &"<hidden>")
            .field("valid_for", &self.valid_for)
            .finish()
    }
}

/// A page of what a server keeps about an account ([`ServerApi::own_data`]).
#[derive(Clone, PartialEq, Eq)]
pub struct OwnDataPage {
    /// Those of `OwnData` in C3 that are on this page, by name, also what
    /// this version does not know. They are whole, except for a list that
    /// takes more than one page: it is alone on each of them.
    pub sections: Map<String, Value>,
    /// Set while there is more: where the next page begins.
    pub next_cursor: Option<String>,
}

impl fmt::Debug for OwnDataPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sections: Vec<_> = self.sections.keys().collect();
        f.debug_struct("OwnDataPage")
            .field("sections", &sections)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The app keeps what its server says for when that does not answer.
    #[test]
    fn what_an_older_version_of_the_app_kept_of_a_server_is_still_read() {
        let kept = json!({
            "server_name": "example.org", "version": "1.2.3", "sign_up_methods": ["email"],
            "login_methods": ["email"], "invite_code_required": false, "retention": {},
            "limits": { "members": 5000 }, "relay_available": false, "relay_max_file_bytes": null,
            "directory": false, "announcements": [],
        });
        let info: ServerInfo = serde_json::from_value(kept).unwrap();
        assert_eq!((info.limits.members, info.limits.file_bytes), (Some(5000), None));
        assert_eq!(info.contact, OperatorContact::default());
    }

    #[test]
    fn codes_never_reuse_a_server_code() {
        for code in codes::ALL {
            assert!(code.starts_with("USIR_LOGIN_"), "{code}");
            assert!(crate::error_codes::ALL.iter().all(|info| info.code != *code), "{code}");
        }
    }

    #[test]
    fn methods_have_the_names_of_c3() {
        for method in LoginMethod::ALL {
            assert_eq!(LoginMethod::parse(method.as_str()), Some(method));
            assert_eq!(serde_json::to_value(method).unwrap(), json!(method.as_str()));
        }
        assert_eq!(LoginMethod::parse("wallet"), None);
        assert_eq!(LoginMethod::from(LoginService::Apple), LoginMethod::Apple);
        let signer = ReauthSigner::Service(LoginService::Google);
        assert_eq!(LoginMethod::from(signer), LoginMethod::Google);
    }

    #[test]
    fn a_phone_does_not_take_on_every_puzzle() {
        let usual = Challenge {
            challenge_id: "id".to_owned(),
            memory_kib: 8192,
            iterations: 1,
            salt: [0; 16],
            difficulty: 8,
            valid_for: Duration::from_secs(600),
        };
        assert!(usual.is_bearable());
        for change in [
            |c: &mut Challenge| c.memory_kib = 7,
            |c: &mut Challenge| c.memory_kib = Challenge::MAX_MEMORY_KIB + 1,
            |c: &mut Challenge| c.iterations = 0,
            |c: &mut Challenge| c.iterations = Challenge::MAX_ITERATIONS + 1,
            |c: &mut Challenge| c.difficulty = Challenge::MAX_DIFFICULTY + 1,
        ] {
            let mut changed = usual.clone();
            change(&mut changed);
            assert!(!changed.is_bearable(), "{changed:?}");
        }
    }

    #[test]
    fn keys_sign_what_a_second_verification_is_for() {
        let session = "session".to_owned();
        for (scope, name) in [
            (ReauthScope::MatrixUia { session }, "matrix_uia"),
            (ReauthScope::Deactivate, "deactivate"),
        ] {
            assert_eq!(scope.as_str(), name);
            assert_eq!(scope.purpose().map(ReauthPurpose::as_str), Some(name));
        }
        assert_eq!(ReauthScope::LoginGuard.purpose(), None);
    }

    #[test]
    fn debug_hides_what_must_not_get_into_a_log() {
        let secret = "s3cret";
        let session = CodeSession {
            method: LoginMethod::Email,
            id: secret.to_owned(),
        };
        let shown = [
            format!("{:?}", CodeAddress::Email(format!("{secret}@example.org"))),
            format!("{session:?}"),
            format!(
                "{:?}",
                LoginResult {
                    login_token: secret.to_owned(),
                    user_id: UserId::new("@a:s"),
                    device_id: DeviceId::new("D"),
                    new_account: true,
                    takeover_required: false,
                    valid_for: Duration::from_secs(60),
                }
            ),
            format!(
                "{:?}",
                ServiceLogin {
                    service: LoginService::Google,
                    id_token: secret.to_owned(),
                    server_nonce: [7; 32],
                    answer: None,
                    invite_code: Some(secret.to_owned()),
                }
            ),
            format!(
                "{:?}",
                KeyLogin {
                    public_key: IdentityPublicKey::new("key"),
                    user_id: None,
                    signature: json!({ "signature": secret }),
                    login_only: false,
                    answer: None,
                    invite_code: Some(secret.to_owned()),
                }
            ),
            format!(
                "{:?}",
                ReauthProof::Code {
                    session,
                    code: secret.to_owned(),
                    login_guard: Some(secret.to_owned()),
                }
            ),
            format!(
                "{:?}",
                RelayCredentials {
                    uris: Vec::new(),
                    username: secret.to_owned(),
                    password: secret.to_owned(),
                    valid_for: Duration::from_secs(60),
                    max_file_bytes: 1,
                }
            ),
        ];
        for text in shown {
            assert!(!text.contains(secret), "{text}");
        }
    }
}
