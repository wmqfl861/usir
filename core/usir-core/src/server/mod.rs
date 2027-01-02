// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`Servers`] and [`ServerApi`]: the `/_usir/client/v1` interfaces
//! of C3 over HTTPS.
//!
//! Written by hand and not generated from the contracts: they are OpenAPI
//! 3.1, which the generators for Rust cannot read, and most of the work is
//! in what a generator does not know, such as the limits and checks for the
//! answers of a server that wants to do harm. `wire` has the answers, one
//! structure each; the conformance suite of `usir-testkit` runs against the
//! modules themselves (`tests/devserver.rs`).
//!
//! Nothing here is written to a log, and no error has an address, a token,
//! a code or a text of the server in it.

mod http;
mod wire;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use reqwest::{Method, Url};
use serde_json::{Map, Value, json};
use usir_security::account_id::is_server_name;
use usir_security::b64;
use usir_types::crypto::ReauthCredential;
use usir_types::error::codes::{M_NOT_FOUND, M_UNRECOGNIZED};
use usir_types::media::{MediaClaim, MediaDeclaration};
use usir_types::server_api::{
    Challenge, ChallengeAnswer, Closing, CodeAddress, CodeSent, CodeSession, CommunityMedia, CommunityPreview,
    Deletion, DirectoryCategory, DirectoryPage, DirectoryQuery, FoundServer, KeyChallenge, KeyLogin, ListingStatus,
    LoginGuard, LoginMethod, LoginResult, LoginService, MediaUsage, NewCommunity, NewReport, OwnDataPage, OwnReports,
    Reachability, ReauthProof, ReauthScope, ReauthSigner, ReauthStarted, Reauthenticated, RelayCredentials,
    ReportOperator, ReportReceipt, ReportTarget, ServerAddress, ServerInfo, ServiceLogin, ServiceNonce, Standing,
    Takeover, codes,
};
use usir_types::{
    Clock, CommunityRef, ErrorKind, EventId, Result, RoomId, ServerApi, Servers, Timestamp, UserId, UsirError,
};
use zeroize::Zeroizing;

use self::http::{Answer, Http, MAX_ANSWER_BYTES, MAX_OWN_DATA_BYTES, Request, ServerClock};
use self::wire::{Wire, communities, own_data, reports, standing};

/// How often a server may say that its address is written down elsewhere.
const MAX_REDIRECTS: usize = 3;

/// The clocks of the servers, as their last answers had them, by the URLs of
/// the servers.
type ServerClocks = Arc<Mutex<BTreeMap<String, ServerClock>>>;

/// Finds servers over HTTPS. One for the whole app: its connections are
/// shared by every [`ServerApi`] that it makes, and so is what the servers say
/// about the time.
#[derive(Clone)]
pub struct HttpServers {
    http: Http,
    clocks: ServerClocks,
    /// `https`; tests look servers up without certificates.
    scheme: &'static str,
}

impl HttpServers {
    /// `clock` is asked when a server does not say what time it is.
    pub fn new(clock: Arc<dyn Clock>) -> Result<Self> {
        Ok(Self {
            http: Http::new(clock)?,
            clocks: ServerClocks::default(),
            scheme: "https",
        })
    }

    fn server(&self, address: ServerAddress, access_token: Option<&str>) -> HttpServer {
        HttpServer {
            http: self.http.clone(),
            address,
            access_token: access_token.map(|token| Zeroizing::new(token.to_owned())),
            clocks: Arc::clone(&self.clocks),
        }
    }

    /// The address of the server called `name`: the one in
    /// `/.well-known/matrix/client`, as every Matrix client looks it up, and
    /// without a usable one the name itself.
    async fn look_up(&self, name: &str) -> Result<String> {
        let own = format!("{}://{name}", self.scheme);
        let mut url = parse_url(&format!("{own}/.well-known/matrix/client"))
            .ok_or_else(|| UsirError::invalid_input("not the name of a server"))?;
        for asked in 0..=MAX_REDIRECTS {
            let answer = match self.http.send("find the server", Request::get(url.clone())).await {
                Ok(answer) => answer,
                // Nothing answers at the name, so there is nothing at the name
                // itself either.
                Err(error) if asked == 0 && error.kind == ErrorKind::Network => return Err(error),
                Err(_) => break,
            };
            match answer.status {
                200 => return Ok(self.written_down(&answer).unwrap_or(own)),
                301 | 302 | 303 | 307 | 308 => {
                    let next = answer.location.and_then(|location| url.join(&location).ok());
                    match next.filter(|next| next.scheme() == self.scheme) {
                        Some(next) => url = next,
                        None => break,
                    }
                }
                _ => break,
            }
        }
        Ok(own)
    }

    /// The address in the answer, if it can be one.
    fn written_down(&self, answer: &Answer) -> Option<String> {
        let fields = answer.json()?;
        let url = parse_url(fields.pointer("/m.homeserver/base_url")?.as_str()?)?;
        let plain = url.username().is_empty() && url.password().is_none();
        let usable = url.scheme() == self.scheme && plain && url.query().is_none() && url.fragment().is_none();
        usable.then(|| url.as_str().trim_end_matches('/').to_owned())
    }
}

/// A URL of a host.
fn parse_url(text: &str) -> Option<Url> {
    Url::parse(text).ok().filter(Url::has_host)
}

#[async_trait]
impl Servers for HttpServers {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        let name = name.trim().to_ascii_lowercase();
        if !is_server_name(&name) {
            return Err(UsirError::invalid_input("not the name of a server"));
        }
        let url = self.look_up(&name).await?;
        let server = self.server(ServerAddress { name, url }, None);
        let answer = server.send(Method::GET, SERVER_INFO, None, None).await?;
        let info = wire::read::<wire::Info, _>(&answer, &server.address);
        let info = info.map_err(|error| match answer.status {
            // A U社 server that cannot answer now, as far as one can tell.
            429 | 500..=599 => error,
            200 if error.code == codes::SERVER_MISMATCH => error,
            _ => unsupported_server("no U社 server at that name"),
        })?;
        Ok(FoundServer {
            info,
            api: Arc::new(server),
        })
    }

    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        Arc::new(self.server(address.clone(), access_token))
    }
}

/// What this app cannot use.
fn unsupported_server(what: &str) -> UsirError {
    UsirError::new(ErrorKind::Unsupported, codes::SERVER_UNSUPPORTED, what)
}

const SERVER_INFO: &str = "server_info";

/// The interfaces of one server.
struct HttpServer {
    http: Http,
    address: ServerAddress,
    access_token: Option<Zeroizing<String>>,
    clocks: ServerClocks,
}

impl HttpServer {
    /// Sends a request to `path`, below `/_usir/client/v1/`, which is also
    /// its name in errors.
    async fn send(
        &self,
        method: Method,
        path: &'static str,
        access_token: Option<&str>,
        body: Option<Value>,
    ) -> Result<Answer> {
        let request = Request {
            method,
            url: self.url(path)?,
            access_token,
            body,
            max_answer_bytes: MAX_ANSWER_BYTES,
        };
        self.ask(path, request).await
    }

    /// The URL of `path`, below `/_usir/client/v1/`.
    fn url(&self, path: &str) -> Result<Url> {
        parse_url(&format!("{}/_usir/client/v1/{path}", self.address.url))
            .ok_or_else(|| UsirError::internal("the server has no address"))
    }

    /// Sends `request`, called `step` in errors, and notes what time it is on
    /// the server.
    async fn ask(&self, step: &'static str, request: Request<'_>) -> Result<Answer> {
        let answer = self.http.send(step, request).await?;
        if let Some(clock) = answer.server_clock() {
            let mut clocks = self.clocks.lock().unwrap_or_else(PoisonError::into_inner);
            clocks.insert(self.address.url.clone(), clock);
        }
        Ok(answer)
    }

    /// Asks `path` something that everybody may ask.
    async fn post<W: Wire<T>, T>(&self, path: &'static str, body: Value) -> Result<T> {
        let answer = self.send(Method::POST, path, None, Some(body)).await?;
        wire::read::<W, T>(&answer, &self.address)
    }

    /// Asks `path` something as the account that is logged in here.
    async fn as_account<W: Wire<T>, T>(&self, method: Method, path: &'static str, body: Option<Value>) -> Result<T> {
        let answer = self.send_as_account(method, path, body).await?;
        wire::read::<W, T>(&answer, &self.address)
    }

    async fn send_as_account(&self, method: Method, path: &'static str, body: Option<Value>) -> Result<Answer> {
        let token = self.access_token.as_ref().ok_or_else(UsirError::no_session)?;
        self.send(method, path, Some(token), body).await
    }

    /// Asks what is at `url` as the account that is logged in here, where
    /// the URL has more than a path. `step` names it in errors, which must
    /// not say what is in the URL.
    async fn look_up<W: Wire<T>, T>(&self, step: &'static str, url: Url, max_answer_bytes: usize) -> Result<T> {
        let token = self.access_token.as_ref().ok_or_else(UsirError::no_session)?;
        let request = Request {
            access_token: Some(token),
            max_answer_bytes,
            ..Request::get(url)
        };
        wire::read::<W, T>(&self.ask(step, request).await?, &self.address)
    }

    /// The page from `cursor` on of what is at `path`, which is also its name
    /// in errors. `None` from a server that is older than this interface.
    async fn page<W: Wire<T>, T>(
        &self,
        path: &'static str,
        cursor: Option<&str>,
        max_answer_bytes: usize,
    ) -> Result<Option<T>> {
        let mut url = self.url(path)?;
        if let Some(cursor) = cursor {
            url.query_pairs_mut().append_pair("cursor", cursor);
        }
        match self.look_up::<W, T>(path, url, max_answer_bytes).await {
            Err(error) if error.code == M_UNRECOGNIZED => Ok(None),
            page => page.map(Some),
        }
    }
}

/// Adds a community to what a URL asks.
fn about(url: &mut Url, community: &CommunityRef) {
    url.query_pairs_mut()
        .append_pair("server_name", &community.server_name)
        .append_pair("space_id", community.space_id.as_str());
}

/// The most bytes of a page of a community's files: on every page, how much
/// the files of each account take, and a community has thousands of members.
const MAX_MEDIA_BYTES: usize = 2 * 1024 * 1024;

/// The body of a request: those of `fields` that are there, and the version
/// of C3.
fn body<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    let present = fields
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    let version = ("v".to_owned(), json!(1));
    Value::Object(Map::from_iter(present.chain([version])))
}

fn text(text: &str) -> Option<Value> {
    Some(Value::from(text))
}

/// `ChallengeAnswer` of C3.
fn solved(answer: &ChallengeAnswer) -> Option<Value> {
    Some(json!({ "challenge_id": answer.challenge_id, "solution": b64::encode(&answer.solution) }))
}

/// The session of Matrix's user-interactive authentication that a second
/// verification is for.
fn uia_session(scope: &ReauthScope) -> Option<Value> {
    match scope {
        ReauthScope::MatrixUia { session } => text(session),
        ReauthScope::Deactivate | ReauthScope::LoginGuard => None,
    }
}

#[async_trait]
impl ServerApi for HttpServer {
    fn address(&self) -> &ServerAddress {
        &self.address
    }

    fn server_time(&self) -> Option<Timestamp> {
        let clocks = self.clocks.lock().unwrap_or_else(PoisonError::into_inner);
        let clock = clocks.get(&self.address.url)?;
        Some(clock.now(&*self.http.clock))
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        let answer = self.send(Method::GET, SERVER_INFO, None, None).await?;
        wire::read::<wire::Info, _>(&answer, &self.address)
    }

    async fn challenge(&self, method: LoginMethod) -> Result<Challenge> {
        let body = body([("method", text(method.as_str()))]);
        self.post::<wire::Puzzle, _>("auth/challenge", body).await
    }

    async fn send_code(
        &self,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
        invite_code: Option<&str>,
    ) -> Result<CodeSent> {
        let path = match to {
            CodeAddress::Email(_) => "auth/email/start",
            CodeAddress::Phone(_) => "auth/phone/start",
        };
        let body = body([
            ("address", text(to.as_str())),
            ("challenge", solved(answer)),
            ("invite_code", invite_code.and_then(text)),
        ]);
        let answer = self.send(Method::POST, path, None, Some(body)).await?;
        Ok(answer.read::<wire::Sent>()?.check(&answer, to.method()))
    }

    async fn verify_code(&self, session: &CodeSession, code: &str, login_guard: Option<&str>) -> Result<LoginResult> {
        let path = match session.method {
            LoginMethod::Email => "auth/email/verify",
            LoginMethod::Phone => "auth/phone/verify",
            _ => return Err(UsirError::invalid_input("no code is sent for this method")),
        };
        let body = body([
            ("session_id", text(&session.id)),
            ("code", text(code)),
            ("login_guard", login_guard.and_then(text)),
        ]);
        self.post::<wire::Login, _>(path, body).await
    }

    async fn service_nonce(&self, service: LoginService) -> Result<ServiceNonce> {
        let body = body([("provider", text(LoginMethod::from(service).as_str()))]);
        self.post::<wire::Nonce, _>("auth/oidc/nonce", body).await
    }

    async fn log_in_with_service(&self, login: &ServiceLogin) -> Result<LoginResult> {
        let path = match login.service {
            LoginService::Google => "auth/oidc/google",
            LoginService::Apple => "auth/oidc/apple",
        };
        let body = body([
            ("id_token", text(&login.id_token)),
            ("server_nonce", text(&b64::encode(&login.server_nonce))),
            ("challenge", login.answer.as_ref().and_then(solved)),
            ("invite_code", login.invite_code.as_deref().and_then(text)),
        ]);
        self.post::<wire::Login, _>(path, body).await
    }

    async fn key_challenge(&self, user_id: Option<&UserId>) -> Result<KeyChallenge> {
        let body = body([("user_id", user_id.map(UserId::as_str).and_then(text))]);
        self.post::<wire::ForKey, _>("auth/key/challenge", body).await
    }

    async fn verify_key(&self, login: &KeyLogin) -> Result<LoginResult> {
        let body = body([
            ("public_key", text(login.public_key.as_str())),
            ("user_id", login.user_id.as_ref().map(UserId::as_str).and_then(text)),
            ("signature", Some(login.signature.clone())),
            ("challenge", login.answer.as_ref().and_then(solved)),
            ("invite_code", login.invite_code.as_deref().and_then(text)),
            ("login_only", login.login_only.then_some(Value::Bool(true))),
        ]);
        self.post::<wire::Login, _>("auth/key/verify", body).await
    }

    async fn rotate_key(&self, proof: &Value) -> Result<()> {
        let body = body([("proof", Some(proof.clone()))]);
        self.as_account::<wire::Done, _>(Method::POST, "auth/key/rotate", Some(body))
            .await
    }

    async fn start_code_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
    ) -> Result<CodeSent> {
        let body = body([
            ("purpose", text(scope.as_str())),
            ("uia_session", uia_session(scope)),
            ("method", text(to.method().as_str())),
            ("user_id", text(user_id.as_str())),
            ("address", text(to.as_str())),
            ("challenge", solved(answer)),
        ]);
        let answer = self.send(Method::POST, "auth/reauth/start", None, Some(body)).await?;
        Ok(answer.read::<wire::Sent>()?.check(&answer, to.method()))
    }

    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        signer: ReauthSigner,
    ) -> Result<ReauthStarted> {
        let body = body([
            ("purpose", text(scope.as_str())),
            ("uia_session", uia_session(scope)),
            ("method", text(LoginMethod::from(signer).as_str())),
            ("user_id", text(user_id.as_str())),
        ]);
        self.post::<wire::ReauthStarted, _>("auth/reauth/start", body).await
    }

    async fn verify_reauth(&self, proof: &ReauthProof) -> Result<Reauthenticated> {
        let body = match proof {
            ReauthProof::Code {
                session,
                code,
                login_guard,
            } => body([
                ("reauth_id", text(&session.id)),
                ("code", text(code)),
                ("login_guard", login_guard.as_deref().and_then(text)),
            ]),
            ReauthProof::Service { reauth_id, id_token } => body([
                ("reauth_id", text(&b64::encode(reauth_id))),
                ("id_token", text(id_token)),
            ]),
            ReauthProof::Key { reauth_id, signature } => body([
                ("reauth_id", text(&b64::encode(reauth_id))),
                ("signature", Some(signature.clone())),
            ]),
        };
        self.post::<wire::Credential, _>("auth/reauth/verify", body).await
    }

    async fn takeover(&self) -> Result<Option<Takeover>> {
        self.as_account::<wire::TakeoverState, _>(Method::GET, "auth/takeover/status", None)
            .await
    }

    async fn keep_takeover(&self) -> Result<Takeover> {
        let path = "auth/takeover/progress";
        let state = self
            .as_account::<wire::TakeoverState, _>(Method::POST, path, Some(body([])))
            .await?;
        state.ok_or_else(|| http::not_as_agreed(path, "no takeover"))
    }

    async fn complete_takeover(&self) -> Result<()> {
        self.as_account::<wire::Done, _>(Method::POST, "auth/takeover/complete", Some(body([])))
            .await
    }

    async fn deactivate(&self, credential: &ReauthCredential) -> Result<()> {
        let body = body([("credential", text(credential.expose()))]);
        self.post::<wire::Done, _>("auth/deactivate", body).await
    }

    async fn login_guard(&self) -> Result<LoginGuard> {
        self.as_account::<wire::Guard, _>(Method::GET, LOGIN_GUARD, None).await
    }

    async fn set_login_guard(&self, passphrase: &str, credential: Option<&ReauthCredential>) -> Result<()> {
        let body = body([
            ("passphrase", text(passphrase)),
            ("credential", credential.map(ReauthCredential::expose).and_then(text)),
        ]);
        self.as_account::<wire::Done, _>(Method::PUT, LOGIN_GUARD, Some(body))
            .await
    }

    async fn remove_login_guard(&self, credential: &ReauthCredential) -> Result<()> {
        let body = body([("credential", text(credential.expose()))]);
        self.as_account::<wire::Done, _>(Method::DELETE, LOGIN_GUARD, Some(body))
            .await
    }

    async fn relay_credentials(&self) -> Result<RelayCredentials> {
        self.as_account::<wire::RelayAccess, _>(Method::GET, "relay/credentials", None)
            .await
    }

    async fn preview_community(&self, community: &CommunityRef) -> Result<CommunityPreview> {
        let step = "communities/preview";
        let mut url = self.url(step)?;
        about(&mut url, community);
        self.look_up::<communities::Preview, _>(step, url, MAX_ANSWER_BYTES)
            .await
    }

    async fn create_community(&self, new: &NewCommunity, request_id: &str) -> Result<CommunityRef> {
        let body = body([
            ("name", text(&new.name)),
            ("description", new.description.as_deref().and_then(text)),
            ("avatar", new.avatar.as_deref().and_then(text)),
            ("join_mode", text(new.join_mode.as_str())),
            ("retention_days", new.retention_days.map(Value::from)),
            ("request_id", text(request_id)),
        ]);
        self.as_account::<communities::Created, _>(Method::POST, "communities", Some(body))
            .await
    }

    async fn directory_categories(&self) -> Result<Vec<DirectoryCategory>> {
        self.as_account::<communities::Categories, _>(Method::GET, "directory/categories", None)
            .await
    }

    async fn search_directory(&self, query: &DirectoryQuery) -> Result<DirectoryPage> {
        let body = body([
            ("q", query.text.as_deref().and_then(text)),
            ("category", query.category.as_deref().and_then(text)),
            ("tag", query.tag.as_deref().and_then(text)),
            ("lang", query.language.as_deref().and_then(text)),
            ("cursor", query.cursor.as_deref().and_then(text)),
        ]);
        self.as_account::<communities::Found, _>(Method::POST, "directory/search", Some(body))
            .await
    }

    async fn listing_status(&self, space_id: &RoomId) -> Result<ListingStatus> {
        if !communities::is_room(space_id) {
            return Err(UsirError::invalid_input("not the ID of a space"));
        }
        let step = "directory/communities";
        let mut url = self.url(step)?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(space_id.as_str());
        }
        self.look_up::<communities::Listing, _>(step, url, MAX_ANSWER_BYTES)
            .await
    }

    async fn declare_media(&self, declaration: &MediaDeclaration) -> Result<MediaClaim> {
        let (kind, community, channel_key) = communities::kind_of(&declaration.used_for);
        let body = body([
            ("mxc_uri", text(declaration.uri.as_str())),
            ("kind", text(kind)),
            ("community", community.map(|community| json!(community))),
            ("channel_key", channel_key.and_then(text)),
            ("size", Some(json!(declaration.size))),
            ("media_type", declaration.media_type.as_deref().and_then(text)),
        ]);
        self.as_account::<communities::Claim, _>(Method::POST, "media/declare", Some(body))
            .await
    }

    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        let body = body([
            ("claim_id", text(claim_id)),
            ("room_id", shown_by.and_then(|(room, _)| text(room.as_str()))),
            ("event_id", shown_by.and_then(|(_, event)| text(event.as_str()))),
        ]);
        self.as_account::<wire::Done, _>(Method::POST, "media/confirm", Some(body))
            .await
    }

    async fn release_media(&self, claim_id: &str) -> Result<()> {
        let body = body([("claim_id", text(claim_id))]);
        self.as_account::<wire::Done, _>(Method::POST, "media/release", Some(body))
            .await
    }

    async fn media_usage(&self, community: Option<&CommunityRef>) -> Result<MediaUsage> {
        let step = "media/usage";
        let mut url = self.url(step)?;
        if let Some(community) = community {
            about(&mut url, community);
        }
        self.look_up::<communities::Usages, _>(step, url, MAX_ANSWER_BYTES)
            .await
    }

    async fn community_media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        let step = "media/list";
        let mut url = self.url(step)?;
        about(&mut url, community);
        if let Some(cursor) = cursor {
            url.query_pairs_mut().append_pair("cursor", cursor);
        }
        self.look_up::<communities::Media, _>(step, url, MAX_MEDIA_BYTES).await
    }

    async fn server_reachability(&self, server_name: &str) -> Result<Reachability> {
        // A URL loses `.` and `..`, which are the name of no host either.
        if !is_server_name(server_name) || [".", ".."].contains(&server_name) {
            return Err(UsirError::invalid_input("not the name of a server"));
        }
        let mut url = self.url("servers")?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(server_name).push("reachability");
        }
        self.look_up::<communities::Reached, _>("servers/reachability", url, MAX_ANSWER_BYTES)
            .await
    }

    async fn report_operators(&self, target: &ReportTarget, forward: bool) -> Result<Vec<ReportOperator>> {
        let body = body([
            ("target", Some(reports::target(target))),
            ("forward", Some(json!(forward))),
        ]);
        let answer = self
            .send_as_account(Method::POST, "reports/recipients", Some(body))
            .await?;
        let recipients: reports::Recipients = answer.read()?;
        recipients.check(&answer, &self.address, target)
    }

    async fn submit_report(&self, report: &NewReport) -> Result<ReportReceipt> {
        let evidence = report.evidence.iter().map(reports::evidence).collect();
        let body = body([
            ("target", Some(reports::target(&report.target))),
            ("reason", Some(json!(report.reason))),
            ("comment", report.comment.as_deref().and_then(text)),
            ("evidence", Some(evidence)),
            ("forward", Some(json!(report.forward))),
        ]);
        let answer = self.send_as_account(Method::POST, "reports", Some(body)).await?;
        let receipt: reports::Receipt = answer.read()?;
        receipt.check(&answer, &self.address, report)
    }

    async fn own_reports(&self, cursor: Option<&str>) -> Result<Option<OwnReports>> {
        self.page::<reports::Reported, _>("reports", cursor, MAX_ANSWER_BYTES)
            .await
    }

    async fn standing(&self) -> Result<Standing> {
        let standing = self.as_account::<standing::AccountStanding, _>(Method::GET, "account/standing", None);
        match standing.await {
            // The server is older than this interface.
            Err(error) if error.code == M_UNRECOGNIZED => Ok(Standing::default()),
            standing => standing,
        }
    }

    async fn closing(&self, space_id: &RoomId) -> Result<Option<Closing>> {
        if !communities::is_room(space_id) {
            return Err(UsirError::invalid_input("not the ID of a space"));
        }
        let mut url = self.url("communities")?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(space_id.as_str()).push("closure");
        }
        let closing = self.look_up::<standing::Closed, _>("communities/closure", url, MAX_ANSWER_BYTES);
        match closing.await {
            // Nobody is closing it, or it is not the account's; or the server
            // is older than this interface.
            Err(error) if [M_NOT_FOUND, M_UNRECOGNIZED].contains(&error.code.as_str()) => Ok(None),
            closing => closing.map(Some),
        }
    }

    async fn deletion(&self, room_id: &RoomId, event_id: &EventId) -> Result<Option<Deletion>> {
        if !communities::is_room(room_id) || !communities::is_event(event_id) {
            return Err(UsirError::invalid_input("not the ID of a message"));
        }
        let mut url = self.url("messages")?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(room_id.as_str()).push(event_id.as_str()).push("deletion");
        }
        let deletion = self.look_up::<standing::Deleted, _>("messages/deletion", url, MAX_ANSWER_BYTES);
        match deletion.await {
            // No operator deleted it, or it is not the account's; or the
            // server is older than this interface.
            Err(error) if [M_NOT_FOUND, M_UNRECOGNIZED].contains(&error.code.as_str()) => Ok(None),
            deletion => deletion.map(Some),
        }
    }

    async fn own_data(&self, cursor: Option<&str>) -> Result<Option<OwnDataPage>> {
        self.page::<own_data::Page, _>("account/data", cursor, MAX_OWN_DATA_BYTES)
            .await
    }
}

const LOGIN_GUARD: &str = "auth/login_guard";
