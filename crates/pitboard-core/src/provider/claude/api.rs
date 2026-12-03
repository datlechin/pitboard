//! What Pitboard asks of Anthropic: who a login belongs to and how much it has left, with the
//! banked resets it holds, all read with an access token; fresh tokens for a parked login;
//! and, when somebody asks for it, the spending of a banked reset (`banked_resets`).
//!
//! Renewing is only ever done for a parked login, which Pitboard alone holds. The login
//! signed in is Claude Code's to renew: two holders renewing one refresh chain would break
//! it for both.

use crate::api::{Refusal, agent, retry_after, server_time, test_base};
use crate::banked::{Grant, Held, ResetKind, Spend};
use crate::context::Context;
use crate::permit::Permit;
use crate::provider::{Owner, ProviderError, ProviderId};
use crate::usage::{self, Snapshot};
use serde_json::Value;

pub(crate) const BASE: &str = "https://api.anthropic.com";
pub(crate) const AUTH_BASE: &str = "https://platform.claude.com";

/// Claude Code's own OAuth client, which every login it stores was issued to.
const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";

fn base(ctx: &Context) -> String {
    test_base(ctx).unwrap_or_else(|| BASE.to_string())
}

fn auth_base(ctx: &Context) -> String {
    test_base(ctx).unwrap_or_else(|| AUTH_BASE.to_string())
}

const SERVICE: &str = ProviderId::Claude.service();

/// Fresh tokens for a parked login, as the token endpoint returns them.
#[cfg_attr(not(feature = "test-support"), allow(unreachable_pub))]
#[derive(Debug, Clone, PartialEq)]
pub struct Renewed {
    pub access_token: String,
    /// `None` when the server keeps the refresh token it was given.
    pub refresh_token: Option<String>,
    pub expires_in: i64,
    pub refresh_token_expires_in: Option<i64>,
    pub scopes: Option<Vec<String>>,
    /// When the server said it was, from the response's `Date` header, in epoch seconds.
    ///
    /// The lifetimes above are relative, so whatever they are added to decides when the
    /// login expires. Adding them to this machine's clock makes a wrong clock a wrong
    /// expiry: running ahead, a freshly renewed park reads as lapsed and every status
    /// renews it again, rotating the refresh chain on a loop; running behind, a lapsed
    /// park looks restorable and a switch installs a login that cannot work. Anchored to
    /// the answer's own clock, neither happens.
    ///
    /// `None` where the server sent no `Date`, and then the local clock is all there is.
    pub at: Option<i64>,
    /// Whose login it is, where the answer names its account, email and organisation (the
    /// register's `token_answer_names_the_login`).
    pub owner: Option<Owner>,
}

/// What `POST /api/oauth/validate` says of an access token (the register's
/// `validate_names_the_login`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Validated {
    pub(crate) account_uuid: String,
    /// `None` where the answer names no organisation.
    pub(crate) organization_uuid: Option<String>,
}

/// What Pitboard asks Anthropic, as a seam.
///
/// The loopback server the integration tests run answers requests, which proves the
/// parsing and the wiring. What it cannot produce on demand is the half that decides
/// behaviour: a request that times out, a 429, a refresh token Anthropic has stopped
/// accepting. Those are the answers the engine has to be right about.
pub(crate) trait Api: Send + Sync + std::fmt::Debug {
    fn validate(&self, ctx: &Context, access_token: &str) -> Result<Validated, ProviderError>;
    fn owner(&self, ctx: &Context, access_token: &str) -> Result<Owner, ProviderError>;
    fn usage(&self, ctx: &Context, access_token: &str) -> Result<Snapshot, ProviderError>;
    /// The token exchange, which spends `refresh_token` as it answers, so it takes the
    /// [`Permit`] only the one gate every change passes makes.
    fn renew(
        &self,
        ctx: &Context,
        permit: Permit,
        refresh_token: &str,
        scopes: &[String],
        client_id: Option<&str>,
    ) -> Result<Renewed, ProviderError>;
    /// The banked resets the account holds, by the ids a spend names them by.
    fn reset_grants(&self, ctx: &Context, access_token: &str) -> Result<Vec<Grant>, ProviderError>;
    /// Spends the banked reset `grant` names under `key`, which makes asking again spend no more.
    fn spend_reset(
        &self,
        ctx: &Context,
        permit: Permit,
        access_token: &str,
        organization: &str,
        grant: &str,
        key: &str,
    ) -> Result<Spend, ProviderError>;
}

/// Anthropic, over the network. What every real context uses.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Anthropic;

impl Api for Anthropic {
    fn validate(&self, ctx: &Context, access_token: &str) -> Result<Validated, ProviderError> {
        ask_validate(ctx, access_token)
    }

    fn owner(&self, ctx: &Context, access_token: &str) -> Result<Owner, ProviderError> {
        ask_owner(ctx, access_token)
    }

    fn usage(&self, ctx: &Context, access_token: &str) -> Result<Snapshot, ProviderError> {
        ask_usage(ctx, access_token)
    }

    fn renew(
        &self,
        ctx: &Context,
        permit: Permit,
        refresh_token: &str,
        scopes: &[String],
        client_id: Option<&str>,
    ) -> Result<Renewed, ProviderError> {
        ask_renew(ctx, permit, refresh_token, scopes, client_id)
    }

    fn reset_grants(&self, ctx: &Context, access_token: &str) -> Result<Vec<Grant>, ProviderError> {
        Ok(grants(&ask_usage_body(ctx, access_token)?).unwrap_or_default())
    }

    fn spend_reset(
        &self,
        ctx: &Context,
        permit: Permit,
        access_token: &str,
        organization: &str,
        grant: &str,
        key: &str,
    ) -> Result<Spend, ProviderError> {
        ask_spend(ctx, permit, access_token, organization, grant, key)
    }
}

/// Ask Anthropic through this context.
pub(crate) fn validate(ctx: &Context, access_token: &str) -> Result<Validated, ProviderError> {
    ctx.api().validate(ctx, access_token)
}

pub(crate) fn owner(ctx: &Context, access_token: &str) -> Result<Owner, ProviderError> {
    ctx.api().owner(ctx, access_token)
}

pub(crate) fn usage(ctx: &Context, access_token: &str) -> Result<Snapshot, ProviderError> {
    ctx.api().usage(ctx, access_token)
}

pub(crate) fn reset_grants(ctx: &Context, access_token: &str) -> Result<Vec<Grant>, ProviderError> {
    ctx.api().reset_grants(ctx, access_token)
}

pub(crate) fn spend_reset(
    ctx: &Context,
    permit: Permit,
    access_token: &str,
    organization: &str,
    grant: &str,
    key: &str,
) -> Result<Spend, ProviderError> {
    ctx.api()
        .spend_reset(ctx, permit, access_token, organization, grant, key)
}

pub(crate) fn renew(
    ctx: &Context,
    permit: Permit,
    refresh_token: &str,
    scopes: &[String],
    client_id: Option<&str>,
) -> Result<Renewed, ProviderError> {
    ctx.api()
        .renew(ctx, permit, refresh_token, scopes, client_id)
}

fn get(ctx: &Context, path: &str, access_token: &str) -> Result<Value, ProviderError> {
    let response = agent(ctx)
        .get(format!("{}{path}", base(ctx)))
        .header("Authorization", format!("Bearer {access_token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .call()
        .map_err(network)?;
    read(response)
}

// As Claude Code sends it (`validate_names_the_login`).
fn post(ctx: &Context, path: &str, access_token: &str) -> Result<Value, ProviderError> {
    let response = agent(ctx)
        .post(format!("{}{path}", base(ctx)))
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Content-Type", "application/json")
        .send_empty()
        .map_err(network)?;
    read(response)
}

fn read(mut response: ureq::http::Response<ureq::Body>) -> Result<Value, ProviderError> {
    match response.status().as_u16() {
        200 => {
            let body = response.body_mut().read_to_string().map_err(network)?;
            serde_json::from_str(&body).map_err(malformed)
        }
        429 => Err(ProviderError::RateLimited {
            service: SERVICE,
            retry_after: retry_after(response.headers()),
        }),
        401 | 403 => {
            let refusal = Refusal::of(&mut response);
            if refuses_the_account(&refusal) {
                Err(ProviderError::Refused {
                    service: SERVICE,
                    refusal: Box::new(refusal),
                })
            } else {
                Err(ProviderError::Unauthorized)
            }
        }
        _ => Err(ProviderError::answered(SERVICE, Refusal::of(&mut response))),
    }
}

// A 401 or 403 that no renewal mends, as Claude Code tells one apart (`account_refusals`).
fn refuses_the_account(refusal: &Refusal) -> bool {
    let verification = refusal.status == 403
        && refusal.kind.as_deref() == Some("permission_error")
        && refusal.code.as_deref() == Some("verification_required");
    let organisation = refusal.message.as_deref().is_some_and(|message| {
        message.contains("OAuth authentication is currently not allowed for this organization")
    });
    verification || organisation
}

// As Claude Code reads the token endpoint (`token_refusals`).
fn token_refused(refusal: Refusal) -> ProviderError {
    let error = refusal.oauth_error();
    if matches!(refusal.status, 400 | 401 | 403)
        && matches!(error, Some("invalid_grant" | "access_denied"))
        && refusal.message.as_deref() == Some("account_on_hold")
    {
        return ProviderError::OnHold {
            service: SERVICE,
            link: refusal.link.as_deref().and_then(anthropic_page),
        };
    }
    if matches!(refusal.status, 400 | 401) && error == Some("invalid_grant") {
        return ProviderError::InvalidGrant { service: SERVICE };
    }
    ProviderError::answered(SERVICE, refusal)
}

// Only a page of Anthropic's own, as Claude Code opens one (`token_refusals`).
fn anthropic_page(link: &str) -> Option<String> {
    let uri = link.parse::<ureq::http::Uri>().ok()?;
    let authority = uri.authority()?;
    let plain = !authority.as_str().contains('@') && authority.port().is_none();
    (uri.scheme_str() == Some("https")
        && plain
        && matches!(
            authority.host(),
            "portal.anthropic.com" | "claude.ai" | "platform.claude.com"
        ))
    .then(|| link.to_owned())
}

fn network(error: impl std::fmt::Display) -> ProviderError {
    ProviderError::Network {
        service: SERVICE,
        detail: error.to_string(),
    }
}

fn malformed(error: impl std::fmt::Display) -> ProviderError {
    ProviderError::Malformed {
        service: SERVICE,
        detail: error.to_string(),
    }
}

/// The request Claude Code makes to renew its own login, for a parked one. The scopes asked
/// for are the ones the login already has, so the answer can never be `invalid_scope`.
///
/// A login issued to another client carries its own `clientId`, and Claude Code renews it
/// as that client. Renewing it as the first-party one would be a different login.
fn ask_renew(
    ctx: &Context,
    _: Permit,
    refresh_token: &str,
    scopes: &[String],
    client_id: Option<&str>,
) -> Result<Renewed, ProviderError> {
    let body = serde_json::json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
        "client_id": client_id.unwrap_or(CLIENT_ID),
        "scope": scopes.join(" "),
    });
    let mut response = agent(ctx)
        .post(format!("{}/v1/oauth/token", auth_base(ctx)))
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(network)?;
    let status = response.status().as_u16();
    let at = server_time(response.headers());
    let rate_limit_wait = retry_after(response.headers());
    let text = response.body_mut().read_to_string().map_err(network)?;
    match status {
        200 => {
            let body: Value = serde_json::from_str(&text).map_err(malformed)?;
            parse_renewed(&body, at)
        }
        429 => Err(ProviderError::RateLimited {
            service: SERVICE,
            retry_after: rate_limit_wait,
        }),
        status => Err(token_refused(Refusal::answered(
            status,
            response.headers(),
            &text,
        ))),
    }
}

fn parse_renewed(body: &Value, at: Option<i64>) -> Result<Renewed, ProviderError> {
    let text = |key: &str| body.get(key).and_then(Value::as_str).map(str::to_owned);
    let named = |pointer: &str| {
        body.pointer(pointer)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let owner = match (
        named("/account/uuid"),
        named("/account/email_address"),
        named("/organization/uuid"),
    ) {
        (Some(account_uuid), Some(email), Some(organization_uuid)) => Some(Owner {
            account_uuid,
            email,
            organization_uuid,
        }),
        _ => None,
    };
    Ok(Renewed {
        access_token: text("access_token").ok_or_else(|| malformed("no access_token"))?,
        refresh_token: text("refresh_token"),
        expires_in: body
            .get("expires_in")
            .and_then(Value::as_i64)
            .ok_or_else(|| malformed("no expires_in"))?,
        refresh_token_expires_in: body.get("refresh_token_expires_in").and_then(Value::as_i64),
        scopes: text("scope").map(|s| s.split_whitespace().map(str::to_owned).collect()),
        at,
        owner,
    })
}

fn ask_validate(ctx: &Context, access_token: &str) -> Result<Validated, ProviderError> {
    parse_validated(&post(ctx, "/api/oauth/validate", access_token)?)
}

fn parse_validated(body: &Value) -> Result<Validated, ProviderError> {
    if body.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ProviderError::Unauthorized);
    }
    let text = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Ok(Validated {
        account_uuid: text("account_uuid").ok_or_else(|| malformed("no account_uuid"))?,
        organization_uuid: text("organization_uuid"),
    })
}

fn ask_owner(ctx: &Context, access_token: &str) -> Result<Owner, ProviderError> {
    let body = get(ctx, "/api/oauth/profile", access_token)?;
    parse_owner(&body)
}

// The account's usage, with the banked resets it holds, as Claude Code asks for them: an
// answer that spends nothing (`banked_resets`).
const USAGE: &str = "/api/oauth/usage?cedar_ember=1&skip_spend=1";

// Claude Code's `x-app` and `User-Agent`, as 2.1.335 sends them: Anthropic answers the usage
// request with banked resets, and takes a claim of one, only from Claude Code (`banked_resets`).
fn as_claude_code<B>(request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
    request
        .header("x-app", "cli")
        .header("User-Agent", "claude-cli/2.1.335 (external, cli)")
}

fn ask_usage_body(ctx: &Context, access_token: &str) -> Result<Value, ProviderError> {
    let response = as_claude_code(agent(ctx).get(format!("{}{USAGE}", base(ctx))))
        .header("Authorization", format!("Bearer {access_token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .call()
        .map_err(network)?;
    read(response)
}

fn ask_usage(ctx: &Context, access_token: &str) -> Result<Snapshot, ProviderError> {
    let body = ask_usage_body(ctx, access_token)?;
    Ok(Snapshot {
        banked_resets: grants(&body)
            .map(|grants| grants.into_iter().map(|grant| grant.held).collect()),
        ..usage::from_usage_object(&body, ctx.now())
    })
}

// The banked resets the answer's `cedar_ember` says the account holds, as Claude Code reads
// them (`banked_resets`): nothing where the account is not offered them, and a grant
// Claude Code would not read left out, as it leaves one out.
fn grants(body: &Value) -> Option<Vec<Grant>> {
    let block = body.get("cedar_ember")?;
    if block.get("eligible").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let listed = block.get("grants").and_then(Value::as_array);
    Some(listed.into_iter().flatten().filter_map(grant).collect())
}

fn grant(item: &Value) -> Option<Grant> {
    let id = item.get("id").and_then(Value::as_str).filter(|id| {
        (1..=40).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    })?;
    let left = u32::try_from(item.get("resets_left")?.as_u64()?).ok()?;
    let flag = |key: &str| item.get(key).and_then(Value::as_bool).unwrap_or(false);
    let clears: Vec<&str> = item
        .get("clears")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let kind = match item.get("type").and_then(Value::as_str) {
        _ if flag("gives_back_weekly") => ResetKind::Fable,
        Some("session") => ResetKind::Session,
        Some("weekly") => ResetKind::Weekly,
        Some("full") => ResetKind::Full,
        _ => match (
            clears.contains(&"five_hour"),
            clears.iter().any(|limit| *limit != "five_hour"),
        ) {
            (true, false) => ResetKind::Session,
            (false, true) => ResetKind::Weekly,
            _ => ResetKind::Full,
        },
    };
    Some(Grant {
        id: id.to_owned(),
        held: Held {
            kind,
            left,
            use_by: item
                .get("ends_at")
                .and_then(Value::as_str)
                .and_then(|at| at.parse::<jiff::Timestamp>().ok())
                .map(jiff::Timestamp::as_second),
            usable: flag("usable_now") && !flag("paused"),
        },
    })
}

// A POST naming the program, the grant and `key`, the request's idempotency key, as Claude
// Code sends it (`banked_resets`).
fn ask_spend(
    ctx: &Context,
    _: Permit,
    access_token: &str,
    organization: &str,
    grant: &str,
    key: &str,
) -> Result<Spend, ProviderError> {
    let request = serde_json::json!({
        "program": "cedar_ember",
        "grant_id": grant,
        "request_id": key,
    });
    let response = as_claude_code(agent(ctx).post(format!(
        "{}/api/organizations/{organization}/reset_rate_limits",
        base(ctx)
    )))
    .header("Authorization", format!("Bearer {access_token}"))
    .header("anthropic-beta", "oauth-2025-04-20")
    .header("Content-Type", "application/json")
    .send(request.to_string())
    .map_err(network)?;
    Ok(spent(&read(response)?))
}

// Its `result`, as Claude Code reads it (`banked_resets`), which takes one it does not
// know for `unavailable`: nothing spent.
fn spent(body: &Value) -> Spend {
    let said = |key: &str| body.get(key).and_then(Value::as_str);
    match said("result") {
        Some("reset") => Spend::Reset,
        Some("already_used") => Spend::AlreadySpent,
        Some("not_limited") => Spend::NothingToReset,
        Some("cooldown") => {
            Spend::Declined("Anthropic takes another only once the last one's cooldown ends".into())
        }
        Some("ineligible") => {
            Spend::Declined("Anthropic does not offer it this account now".into())
        }
        _ => match said("reason") {
            Some("reset_unconfirmed" | "stamp_indeterminate") => {
                Spend::Unconfirmed("Anthropic could not confirm it".into())
            }
            Some("unknown_grant" | "expired") => Spend::NoneHeld,
            _ => Spend::Declined("Anthropic could not reset its limits now".into()),
        },
    }
}

fn parse_owner(body: &Value) -> Result<Owner, ProviderError> {
    let text = |path: &[&str]| -> Result<String, ProviderError> {
        path.iter()
            .try_fold(body, |v, key| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| malformed(format!("no {}", path.join("."))))
    };
    Ok(Owner {
        account_uuid: text(&["account", "uuid"])?,
        email: text(&["account", "email"])?,
        organization_uuid: text(&["organization", "uuid"])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The banked resets an account holds are its `cedar_ember` grants, of a kind as Claude
    /// Code names them: by `gives_back_weekly`, its `type`, or the limits it `clears`. Each
    /// says how many it holds, when they lapse and whether one can be spent now. A grant
    /// Claude Code would not read is left out, and an account Anthropic does not offer them to
    /// holds none Pitboard says.
    #[test]
    fn the_banked_resets_are_read_from_the_cedar_ember_block() {
        let body = serde_json::json!({
            "limits": [],
            "cedar_ember": {
                "eligible": true,
                "at_limit": false,
                "next_grant_id": "g-session",
                "grants": [
                    {"id": "g-session", "label": "", "resets_total": 3, "resets_left": 2,
                     "starts_at": "2026-11-20T08:00:00Z", "ends_at": "2026-12-20T08:00:00Z",
                     "clears": ["five_hour"], "paused": false, "usable_now": true,
                     "use_requires_limit": false, "percent_used": {}, "blocking": []},
                    {"id": "g-weekly", "resets_left": 1, "clears": ["seven_day"],
                     "usable_now": false, "use_requires_limit": true},
                    {"id": "g-typed", "resets_left": 1, "type": "full", "clears": [],
                     "usable_now": true, "paused": true},
                    {"id": "g-fable", "resets_left": 1, "clears": ["seven_day_overage_included"],
                     "gives_back_weekly": true, "usable_now": true},
                    {"id": "g-both", "resets_left": 1, "clears": ["five_hour", "seven_day"],
                     "usable_now": true},
                    {"id": "Not An Id", "resets_left": 1, "usable_now": true},
                    {"id": "g-no-count", "usable_now": true}
                ]
            }
        });
        let read: Vec<(String, ResetKind, u32, Option<i64>, bool)> = grants(&body)
            .expect("offered")
            .into_iter()
            .map(|grant| {
                let held = grant.held;
                (grant.id, held.kind, held.left, held.use_by, held.usable)
            })
            .collect();
        assert_eq!(
            read,
            [
                (
                    "g-session".into(),
                    ResetKind::Session,
                    2,
                    Some(1_797_753_600),
                    true
                ),
                ("g-weekly".into(), ResetKind::Weekly, 1, None, false),
                ("g-typed".into(), ResetKind::Full, 1, None, false),
                ("g-fable".into(), ResetKind::Fable, 1, None, true),
                ("g-both".into(), ResetKind::Full, 1, None, true),
            ]
        );
        for unoffered in [
            serde_json::json!({"limits": []}),
            serde_json::json!({"cedar_ember": null}),
            serde_json::json!({"cedar_ember": {"eligible": false, "ineligible_reason": "tier"}}),
        ] {
            assert_eq!(grants(&unoffered), None, "{unoffered}");
        }
        let none = serde_json::json!({"cedar_ember": {"eligible": true, "grants": []}});
        assert_eq!(grants(&none), Some(Vec::new()));
    }

    /// The `cedar_ember` block of one Team account's answer on 2026-12-03, asked as Claude Code
    /// asks: a full reset already spent, and a Fable reset, which Anthropic types `full`, that
    /// can be spent now.
    #[test]
    fn a_measured_answer_holds_one_fable_reset() {
        let body = serde_json::json!({"cedar_ember": {
            "eligible": true, "ineligible_reason": null, "at_limit": false, "exhausted": [],
            "grants": [
                {"id": "full-reset-2611", "label": "One full limit reset (November 2026)",
                 "resets_total": 1, "resets_left": 0,
                 "starts_at": "2026-11-10T21:30:00+00:00", "ends_at": "2026-12-10T22:00:00+00:00",
                 "clears": ["five_hour", "seven_day", "seven_day_overage_included"],
                 "paused": false, "usable_now": false, "use_requires_limit": false,
                 "percent_used": {"five_hour": 17, "seven_day": 3, "seven_day_overage_included": 0},
                 "blocking": [], "arm": null, "type": "full",
                 "unavailable_reason": "unavailable", "gives_back_weekly": false},
                {"id": "launch-2610-fable",
                 "label": "New model launch: one Fable reset for Max, Team Premium and Enterprise Premium",
                 "resets_total": 1, "resets_left": 1,
                 "starts_at": "2026-11-09T18:00:00+00:00", "ends_at": "2027-03-09T07:59:00+00:00",
                 "clears": ["five_hour", "seven_day_overage_included"],
                 "paused": false, "usable_now": true, "use_requires_limit": false,
                 "percent_used": {"five_hour": 17, "seven_day_overage_included": 0},
                 "blocking": [], "arm": null, "type": "full",
                 "unavailable_reason": null, "gives_back_weekly": true}
            ],
            "next_grant_id": "launch-2610-fable",
            "weekly_resets_at": "2026-12-09T22:00:00+00:00",
            "cooldown_until": null,
            "paused_held": false
        }});
        let held: Vec<Held> = grants(&body)
            .expect("offered")
            .into_iter()
            .map(|grant| grant.held)
            .collect();
        assert_eq!(
            held,
            [
                Held {
                    kind: ResetKind::Full,
                    left: 0,
                    use_by: Some(1_796_940_000),
                    usable: false,
                },
                Held {
                    kind: ResetKind::Fable,
                    left: 1,
                    use_by: Some(1_804_579_140),
                    usable: true,
                },
            ]
        );
        assert_eq!(
            crate::banked::by_kind(&held),
            [Held {
                kind: ResetKind::Fable,
                left: 1,
                use_by: Some(1_804_579_140),
                usable: true,
            }]
        );
    }

    /// The answer one Team account's claim of its Fable reset had on 2026-12-03.
    #[test]
    fn a_measured_claim_reads_as_spent() {
        let body = serde_json::json!({
            "result": "reset", "reason": null, "reset": true,
            "grant_id": "launch-2610-fable", "resets_left": 0,
            "cleared": ["five_hour", "seven_day_overage_included"],
            "weekly_resets_at": "2026-12-09T22:00:00+00:00",
            "cooldown_until": "2026-12-03T13:14:03.661755+00:00"
        });
        assert_eq!(spent(&body), Spend::Reset);
    }

    /// A spend is read by its `result`, as Claude Code reads it: one it does not know is
    /// `unavailable`, nothing spent, unless its `reason` says the reset went unconfirmed.
    #[test]
    fn a_spend_is_read_by_its_result() {
        let read = |body: Value| spent(&body);
        assert_eq!(
            read(
                serde_json::json!({"result": "reset", "resets_left": 1, "cleared": ["five_hour"]})
            ),
            Spend::Reset
        );
        assert_eq!(
            read(serde_json::json!({"result": "already_used"})),
            Spend::AlreadySpent
        );
        assert_eq!(
            read(serde_json::json!({"result": "not_limited"})),
            Spend::NothingToReset
        );
        assert_eq!(
            read(serde_json::json!({"result": "unavailable", "reason": "expired"})),
            Spend::NoneHeld
        );
        for unconfirmed in ["reset_unconfirmed", "stamp_indeterminate"] {
            assert!(matches!(
                read(serde_json::json!({"result": "unavailable", "reason": unconfirmed})),
                Spend::Unconfirmed(_)
            ));
        }
        for declined in [
            serde_json::json!({"result": "cooldown", "cooldown_until": "2026-12-04T00:00:00Z"}),
            serde_json::json!({"result": "ineligible", "reason": "tier"}),
            serde_json::json!({"result": "unavailable"}),
            serde_json::json!({"result": "something_new"}),
        ] {
            assert!(
                matches!(read(declined.clone()), Spend::Declined(_)),
                "{declined}"
            );
        }
    }
    use serde_json::json;

    #[test]
    fn a_renewal_answer_is_read_as_claude_code_reads_it() {
        let full = json!({
            "access_token": "a2", "refresh_token": "r2", "expires_in": 28_800,
            "refresh_token_expires_in": 2_592_000, "scope": "user:inference user:profile",
            "token_type": "Bearer"
        });
        assert_eq!(
            parse_renewed(&full, Some(1_790_000_000)).unwrap(),
            Renewed {
                access_token: "a2".into(),
                refresh_token: Some("r2".into()),
                expires_in: 28_800,
                refresh_token_expires_in: Some(2_592_000),
                scopes: Some(vec!["user:inference".into(), "user:profile".into()]),
                at: Some(1_790_000_000),
                owner: None,
            }
        );
        let kept = parse_renewed(&json!({"access_token": "a2", "expires_in": 60}), None).unwrap();
        assert_eq!(
            kept.refresh_token, None,
            "no refresh_token means the old one stays"
        );
        assert_eq!(kept.at, None, "no Date header leaves the local clock to it");
        assert!(parse_renewed(&json!({"expires_in": 60}), None).is_err());
    }

    // As Claude Code 2.1.301 reads it into `tokenAccount`.
    #[test]
    fn a_renewal_answer_names_the_login_where_it_names_all_three() {
        let answer = |extra: Value| {
            let mut body = json!({"access_token": "a2", "expires_in": 60});
            body.as_object_mut()
                .expect("an object")
                .extend(extra.as_object().expect("an object").clone());
            parse_renewed(&body, None).expect("read").owner
        };
        assert_eq!(
            answer(json!({
                "account": {"uuid": "acc", "email_address": "a@b.c"},
                "organization": {"uuid": "org"}
            })),
            Some(Owner {
                account_uuid: "acc".into(),
                email: "a@b.c".into(),
                organization_uuid: "org".into(),
            })
        );
        assert_eq!(
            answer(json!({"account": {"uuid": "acc", "email_address": "a@b.c"}})),
            None,
            "a login named with no organisation is asked about instead"
        );
        assert_eq!(answer(json!({})), None);
    }

    // Keys as measured on 2026-10-16 from a Max login: valid, account_uuid,
    // organization_uuid, scopes.
    #[test]
    fn a_validation_names_the_account_and_its_organisation() {
        assert_eq!(
            parse_validated(&json!({
                "valid": true, "account_uuid": "acc", "organization_uuid": "org",
                "scopes": ["user:profile"]
            }))
            .expect("read"),
            Validated {
                account_uuid: "acc".into(),
                organization_uuid: Some("org".into()),
            }
        );
        assert_eq!(
            parse_validated(
                &json!({"valid": true, "account_uuid": "acc", "organization_uuid": null})
            )
            .expect("read")
            .organization_uuid,
            None
        );
        assert!(matches!(
            parse_validated(&json!({"valid": false})),
            Err(ProviderError::Unauthorized)
        ));
        assert!(matches!(
            parse_validated(&json!({"valid": true})),
            Err(ProviderError::Malformed { .. })
        ));
    }

    /// Field names copied from a live response on 2026-09-21.
    #[test]
    fn reads_the_owner_from_the_shape_the_profile_endpoint_returns() {
        let body = json!({
            "account": {
                "uuid": "acc", "email": "a@b.c", "display_name": "A", "full_name": "A",
                "created_at": "2025-10-15T02:36:35Z", "has_claude_max": true, "has_claude_pro": false
            },
            "organization": {
                "uuid": "org", "name": "Org", "organization_type": "claude_max",
                "rate_limit_tier": "default_claude_max_20x", "billing_type": "stripe_subscription"
            },
            "application": {}, "enabled_plugins": []
        });
        assert_eq!(
            parse_owner(&body).unwrap(),
            Owner {
                account_uuid: "acc".into(),
                email: "a@b.c".into(),
                organization_uuid: "org".into(),
            }
        );
    }

    fn refused(status: u16, body: &str) -> ProviderError {
        token_refused(Refusal::read(status, body))
    }

    // Shapes from Claude Code 2.1.301's readers of the token endpoint's errors.
    #[test]
    fn an_account_on_hold_keeps_its_login() {
        let on_hold = |error: &str, link: &str| {
            refused(
                400,
                &json!({"error": error, "error_description": "account_on_hold", "error_uri": link})
                    .to_string(),
            )
        };
        assert!(matches!(
            on_hold("invalid_grant", "https://claude.ai/settings/hold"),
            ProviderError::OnHold { link: Some(link), .. } if link == "https://claude.ai/settings/hold"
        ));
        assert!(matches!(
            on_hold("access_denied", "https://evil.example/claude.ai"),
            ProviderError::OnHold { link: None, .. }
        ));
        for elsewhere in [
            "http://claude.ai/x",
            "https://claude.ai:8443/x",
            "https://someone@claude.ai/x",
            "https://claude.ai.example.com/x",
        ] {
            assert!(
                matches!(
                    on_hold("invalid_grant", elsewhere),
                    ProviderError::OnHold { link: None, .. }
                ),
                "{elsewhere}"
            );
        }
    }

    #[test]
    fn only_invalid_grant_ends_a_refresh_token() {
        assert!(matches!(
            refused(
                400,
                r#"{"error":"invalid_grant","error_description":"Refresh token not found or invalid"}"#
            ),
            ProviderError::InvalidGrant { .. }
        ));
        assert!(matches!(
            refused(401, r#"{"error":{"type":"invalid_grant"}}"#),
            ProviderError::InvalidGrant { .. }
        ));
        let kept = refused(403, r#"{"error":"invalid_grant"}"#);
        assert!(matches!(kept, ProviderError::Refused { .. }), "{kept:?}");
        let no_organisation = refused(
            400,
            r#"{"error":"invalid_request","error_description":"No organization associated with this token"}"#,
        );
        assert_eq!(
            no_organisation.to_string(),
            "Anthropic answered 400: No organization associated with this token"
        );
        assert!(matches!(no_organisation, ProviderError::Refused { .. }));
        assert!(matches!(
            refused(503, ""),
            ProviderError::Unavailable { .. }
        ));
    }

    // Claude Code 2.1.301's `Wqn` and `Xqt`.
    #[test]
    fn a_refusal_of_the_account_is_not_an_expired_token() {
        let verification = Refusal::read(
            403,
            r#"{"type":"error","error":{"type":"permission_error","message":"Verify your account","details":{"error_code":"verification_required"}}}"#,
        );
        assert!(refuses_the_account(&verification));
        let organisation = Refusal::read(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"OAuth authentication is currently not allowed for this organization."}}"#,
        );
        assert!(refuses_the_account(&organisation));
        let expired = Refusal::read(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"OAuth access token is invalid."}}"#,
        );
        assert!(!refuses_the_account(&expired));
        let scope = Refusal::read(
            403,
            r#"{"type":"error","error":{"type":"permission_error","message":"OAuth token does not meet scope requirement user:profile"}}"#,
        );
        assert!(!refuses_the_account(&scope));
    }

    #[test]
    fn a_profile_missing_the_account_is_malformed_rather_than_guessed() {
        assert!(matches!(
            parse_owner(&json!({"organization": {"uuid": "org"}})),
            Err(ProviderError::Malformed { .. })
        ));
    }
}
