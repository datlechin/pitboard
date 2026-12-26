//! Claude Code's credential document, and which parts of it are the account's
//! (`account_scoped_keys`). Nothing outside Claude Code's module knows its layout.

use super::api;
use crate::store;
use serde_json::{Value, json};

// Claude Code's sign-in prunes these with `claudeAiOauth` (account_scoped_keys).
pub(crate) const ACCOUNT_SCOPED: [&str; 11] = [
    "organizationUuid",
    "trustedDeviceToken",
    "trustedDeviceEnrolledAfterRefusalAtMs",
    "enterpriseGateway",
    "designOauth",
    "chatHistoryOauth",
    "cloudSessionsOauth",
    "cloudSessionsSignInEnded",
    "hybridOauth",
    "hybridGatewayAuth",
    "hybridGatewayIdp",
];

// What `/logout` leaves: the account's keys deleted and the machine's, such as MCP tokens, kept.
pub(crate) fn signed_out(document: &Value) -> bool {
    document.is_object() && document.get("claudeAiOauth").is_none() && !moved(document)
}

// Claude Code's login is in its second keychain item (`keychain_overflow`). It names the login
// in what it leaves behind only where it moved more than MCP servers' logins and their like.
pub(crate) fn moved(document: &Value) -> bool {
    document.get("claudeAiOauth").is_none() && document["keychainOverflow"]["login"].is_string()
}

/// Why Pitboard acts on no login [`moved`] finds.
pub(crate) const MOVED: &str =
    "Claude Code keeps this login in a second keychain item, which Pitboard does not read";

// What Claude Code leaves of a login Anthropic refused for good (`dead_login_is_emptied`). A
// login that only lacks a token is another shape, which nothing says Claude Code left.
pub(crate) fn emptied(document: &Value) -> bool {
    let oauth = &document["claudeAiOauth"];
    oauth["refreshToken"] == "" && oauth["accessToken"] == ""
}

// What a park holds: `claudeAiOauth` and the rest of ACCOUNT_SCOPED, so an account comes back
// with every key it left with. Its size is measured in `account_scoped_keys`.
pub(crate) fn slice(document: &Value) -> Result<Value, String> {
    let object = document
        .as_object()
        .ok_or_else(|| "it is not a JSON object".to_string())?;
    let oauth = object
        .get("claudeAiOauth")
        .ok_or_else(|| "it has no claudeAiOauth block".to_string())?;
    let mut slice = serde_json::Map::new();
    slice.insert("claudeAiOauth".into(), oauth.clone());
    for key in ACCOUNT_SCOPED {
        if let Some(value) = object.get(key) {
            slice.insert(key.into(), value.clone());
        }
    }
    Ok(Value::Object(slice))
}

/// The live document with the incoming login in place of the outgoing one, and nothing of
/// the outgoing account left behind. Claude Code makes these keys again as it needs them,
/// which is the state a logout and a fresh login would leave.
pub(crate) fn splice(before: &Value, incoming: &Value) -> Result<Value, String> {
    let mut next = before.clone();
    let document = next
        .as_object_mut()
        .ok_or_else(|| "it is not a JSON object".to_string())?;
    document.insert("claudeAiOauth".into(), oauth_in(incoming).clone());
    // The outgoing account's keys go, and the incoming account's take their place where the
    // park holds them. A park from a version that kept only the OAuth block holds none, and
    // then this is exactly what it always did.
    for key in ACCOUNT_SCOPED {
        match incoming.get(key) {
            Some(value) => document.insert(key.into(), value.clone()),
            None => document.remove(key),
        };
    }
    Ok(next)
}

/// The OAuth block inside a parked login.
///
/// A park holds the account's whole slice of Claude Code's credential document, which is
/// `claudeAiOauth` plus whatever else of [`ACCOUNT_SCOPED`] was there. A park written
/// before that held the OAuth block alone, so a document with no `claudeAiOauth` key is one
/// of those and is the block itself. Reading either shape is what lets a park from an older
/// Pitboard still be restored.
pub(crate) fn oauth_in(document: &Value) -> &Value {
    document.get("claudeAiOauth").unwrap_or(document)
}

/// A non-secret handle on the refresh token, or nothing where there is none, as in a login
/// Claude Code emptied (`dead_login_is_emptied`).
pub(crate) fn fingerprint_of(document: &Value) -> String {
    oauth_in(document)
        .get("refreshToken")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(store::fingerprint)
        .unwrap_or_default()
}

// Stored as Claude Code stores a renewal (`refresh_token_end`): the end never moves later.
pub(crate) fn renewed(document: &Value, fresh: &api::Renewed, now_millis: i64) -> Value {
    let mut next = document.clone();
    // Whatever else the slice holds is kept; only the tokens move.
    let oauth = match next.get_mut("claudeAiOauth") {
        Some(block) => block,
        None => &mut next,
    };
    let Some(fields) = oauth.as_object_mut() else {
        return next;
    };
    fields.insert("accessToken".into(), json!(fresh.access_token));
    if let Some(refresh) = &fresh.refresh_token {
        fields.insert("refreshToken".into(), json!(refresh));
    }
    fields.insert(
        "expiresAt".into(),
        json!(now_millis + fresh.expires_in * 1000),
    );
    // From 1 January 2025 to ten years on, as Claude Code takes a date.
    let plausible = |at: &i64| (1_735_689_600_000..=now_millis + 315_360_000_000).contains(at);
    let had = fields
        .get("refreshTokenExpiresAt")
        .and_then(Value::as_i64)
        .filter(plausible);
    let answered = fresh
        .refresh_token_expires_in
        .map(|seconds| now_millis + seconds * 1000)
        .filter(plausible);
    match had {
        Some(had) => {
            fields.insert(
                "refreshTokenExpiresAt".into(),
                json!(answered.map_or(had, |at| at.min(had))),
            );
        }
        None => {
            fields.remove("refreshTokenExpiresAt");
        }
    }
    if let Some(scopes) = &fresh.scopes {
        fields.insert("scopes".into(), json!(scopes));
    }
    next
}

pub(crate) fn plan(document: &Value) -> Option<String> {
    let oauth = oauth_in(document);
    let kind =
        Some(oauth.get("subscriptionType")?.as_str()?.trim()).filter(|kind| !kind.is_empty())?;
    let multiple = oauth
        .get("rateLimitTier")
        .and_then(Value::as_str)
        .and_then(|tier| tier.rsplit('_').next())
        .filter(|last| {
            last.len() > 1
                && last.ends_with('x')
                && last[..last.len() - 1].bytes().all(|b| b.is_ascii_digit())
        });
    // The login keeps the tier of the old names (the register's `profile_names_the_plan`).
    Some(match (kind, multiple) {
        ("max", Some("20x")) => "Ultra".into(),
        ("max", Some("5x")) => "Max".into(),
        (kind, Some(multiple)) => format!("{} {multiple}", crate::words::capitalised(kind)),
        (kind, None) => crate::words::capitalised(kind),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What gets parked is the account's whole slice, so a switch back restores what was
    /// there rather than the OAuth block and a set of missing keys.
    #[test]
    fn what_is_parked_is_everything_that_belongs_to_the_account() {
        let live = json!({
            "claudeAiOauth": {"refreshToken": "a"},
            "organizationUuid": "org-a",
            "trustedDeviceToken": "device-of-a",
            "enterpriseGateway": {"url": "https://gateway.example"},
            "designOauth": {"refreshToken": "design-of-a"},
            "trustedDeviceEnrolledAfterRefusalAtMs": 1_760_000_000_000_i64,
            "cloudSessionsOauth": {"refreshToken": "cloud-of-a"},
            "chatHistoryOauth": {"accessToken": "history-of-a"},
            "cloudSessionsSignInEnded": true,
            "hybridOauth": {"refreshToken": "organisation-of-a"},
            "hybridGatewayAuth": {"jwt": "gateway-of-a"},
            "hybridGatewayIdp": {"bearer": "idp-of-a"},
            "mcpOAuth": {"a-server": "token"},
            "somethingOfThisMachine": true,
        });
        assert_eq!(
            slice(&live).expect("it has an oauth block"),
            json!({
                "claudeAiOauth": {"refreshToken": "a"},
                "organizationUuid": "org-a",
                "trustedDeviceToken": "device-of-a",
                "enterpriseGateway": {"url": "https://gateway.example"},
                "designOauth": {"refreshToken": "design-of-a"},
                "trustedDeviceEnrolledAfterRefusalAtMs": 1_760_000_000_000_i64,
                "cloudSessionsOauth": {"refreshToken": "cloud-of-a"},
                "chatHistoryOauth": {"accessToken": "history-of-a"},
                "cloudSessionsSignInEnded": true,
                "hybridOauth": {"refreshToken": "organisation-of-a"},
                "hybridGatewayAuth": {"jwt": "gateway-of-a"},
                "hybridGatewayIdp": {"bearer": "idp-of-a"},
            }),
            "everything the account owns, and nothing the machine or another server owns"
        );
    }

    /// Restoring puts the incoming account's keys where the outgoing account's were, and
    /// takes away any the incoming account does not have.
    #[test]
    fn restoring_a_slice_replaces_the_outgoing_accounts_keys_rather_than_only_removing_them() {
        let before = json!({
            "claudeAiOauth": {"refreshToken": "a"},
            "organizationUuid": "org-a",
            "trustedDeviceToken": "device-of-a",
            "designOauth": {"refreshToken": "design-of-a"},
            "mcpOAuth": {"a-server": "token"},
        });
        let incoming = json!({
            "claudeAiOauth": {"refreshToken": "b"},
            "organizationUuid": "org-b",
            "trustedDeviceToken": "device-of-b",
        });
        let after = splice(&before, &incoming).expect("spliced");

        assert_eq!(after["claudeAiOauth"]["refreshToken"], "b");
        assert_eq!(after["organizationUuid"], "org-b");
        assert_eq!(after["trustedDeviceToken"], "device-of-b");
        assert!(
            after.get("designOauth").is_none(),
            "a key the incoming account does not have must not be left holding the \
             outgoing account's value"
        );
        assert_eq!(
            after["mcpOAuth"]["a-server"], "token",
            "and what belongs to neither account stays"
        );
    }

    /// A park written by a version that kept only the OAuth block still restores, and still
    /// clears the outgoing account's keys, which is exactly what it always did.
    #[test]
    fn a_park_from_before_the_slice_still_restores() {
        let before = json!({
            "claudeAiOauth": {"refreshToken": "a"},
            "organizationUuid": "org-a",
            "trustedDeviceToken": "device-of-a",
        });
        let legacy = json!({"refreshToken": "b", "accessToken": "b-access"});
        let after = splice(&before, &legacy).expect("spliced");

        assert_eq!(after["claudeAiOauth"]["refreshToken"], "b");
        assert!(after.get("organizationUuid").is_none());
        assert!(after.get("trustedDeviceToken").is_none());
    }

    #[test]
    fn a_switch_leaves_nothing_of_the_outgoing_account() {
        let before = json!({
            "claudeAiOauth": {"refreshToken": "old"},
            "organizationUuid": "org-a",
            "trustedDeviceToken": "device-of-a",
            "enterpriseGateway": {"url": "https://gateway.example"},
            "designOauth": {"refreshToken": "design-of-a"},
            "trustedDeviceEnrolledAfterRefusalAtMs": 1_760_000_000_000_i64,
            "cloudSessionsOauth": {"refreshToken": "cloud-of-a"},
            "chatHistoryOauth": {"accessToken": "history-of-a"},
            "cloudSessionsSignInEnded": true,
            "hybridOauth": {"refreshToken": "organisation-of-a"},
            "hybridGatewayAuth": {"jwt": "gateway-of-a"},
            "hybridGatewayIdp": {"bearer": "idp-of-a"},
            "somethingOfThisMachine": true,
        });
        let after = splice(&before, &json!({"refreshToken": "new"})).expect("spliced");
        assert_eq!(after["claudeAiOauth"]["refreshToken"], "new");
        assert_eq!(after["somethingOfThisMachine"], true);
        assert_eq!(
            after.as_object().map(serde_json::Map::len),
            Some(2),
            "nothing else is left: {after}"
        );
    }

    /// What the register says a sign-in deletes is what a switch moves.
    #[test]
    fn the_accounts_keys_are_the_ones_the_register_holds() {
        let fact = crate::assumptions::named("account_scoped_keys").expect("listed");
        let mut moved = vec!["claudeAiOauth"];
        moved.extend(ACCOUNT_SCOPED);
        assert_eq!(fact.probe, moved);
    }

    fn on_plan(kind: Value, tier: Value) -> Value {
        json!({"claudeAiOauth": {
            "accessToken": "a",
            "subscriptionType": kind,
            "rateLimitTier": tier,
        }})
    }

    #[test]
    fn the_plan_is_named_with_the_multiple_its_tier_ends_with() {
        assert_eq!(
            plan(&on_plan(json!("team"), json!("default_claude_max_5x"))).as_deref(),
            Some("Team 5x")
        );
        assert_eq!(
            plan(&on_plan(json!("max"), json!("default_claude_max_10x"))).as_deref(),
            Some("Max 10x"),
            "a multiple Anthropic has not renamed is kept"
        );
        assert_eq!(
            plan(&on_plan(json!("pro"), json!("default_claude_ai"))).as_deref(),
            Some("Pro"),
            "a tier that names no multiple adds nothing"
        );
        assert_eq!(
            plan(&on_plan(json!("pro"), Value::Null)).as_deref(),
            Some("Pro")
        );
        assert_eq!(
            plan(&on_plan(Value::Null, json!("default_claude_max_20x"))),
            None
        );
        assert_eq!(plan(&on_plan(json!(""), Value::Null)), None);
        assert_eq!(plan(&json!({"claudeAiOauth": {"accessToken": "a"}})), None);
    }

    #[test]
    fn a_max_plan_takes_the_name_anthropic_gave_it() {
        assert_eq!(
            plan(&on_plan(json!("max"), json!("default_claude_max_20x"))).as_deref(),
            Some("Ultra")
        );
        assert_eq!(
            plan(&on_plan(json!("max"), json!("default_claude_max_5x"))).as_deref(),
            Some("Max")
        );
    }

    #[test]
    fn a_park_of_the_oauth_block_alone_still_says_its_plan() {
        let block = json!({
            "accessToken": "a",
            "subscriptionType": "max",
            "rateLimitTier": "default_claude_max_20x",
        });
        assert_eq!(plan(&block).as_deref(), Some("Ultra"));
        assert_eq!(
            plan(&json!({"claudeAiOauth": block, "organizationUuid": "o"})).as_deref(),
            Some("Ultra")
        );
    }

    #[test]
    fn a_credential_without_claude_ai_oauth_is_refused() {
        assert!(slice(&json!({"slackTag": {}})).is_err());
        assert!(slice(&json!({"claudeAiOauth": {"accessToken": "a"}})).is_ok());
    }

    #[test]
    fn a_renewed_login_is_stored_as_claude_code_stores_its_own() {
        const NOW: i64 = 1_760_000_000_000;
        const DAY: i64 = 86_400_000;
        let parked = json!({
            "accessToken": "a1", "refreshToken": "r1", "expiresAt": 1,
            "refreshTokenExpiresAt": NOW + 10 * DAY, "scopes": ["user:inference"],
            "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"
        });
        let fresh = |ends_in_days: Option<i64>| api::Renewed {
            access_token: "a2".into(),
            refresh_token: Some("r2".into()),
            expires_in: 60,
            refresh_token_expires_in: ends_in_days.map(|days| days * 86_400),
            scopes: None,
            at: None,
            owner: None,
        };
        let next = renewed(&parked, &fresh(Some(5)), NOW);
        assert_eq!(next["accessToken"], "a2");
        assert_eq!(next["refreshToken"], "r2");
        assert_eq!(next["expiresAt"], NOW + 60_000);
        assert_eq!(
            next["refreshTokenExpiresAt"],
            NOW + 5 * DAY,
            "an earlier end"
        );
        assert_eq!(
            next["scopes"],
            json!(["user:inference"]),
            "kept when not answered"
        );
        assert_eq!(
            next["subscriptionType"], "max",
            "what renewal does not touch stays"
        );

        assert_eq!(
            renewed(&parked, &fresh(Some(30)), NOW)["refreshTokenExpiresAt"],
            NOW + 10 * DAY,
            "a renewal never moves the end later"
        );

        let kept = api::Renewed {
            refresh_token: None,
            ..fresh(None)
        };
        let next = renewed(&parked, &kept, NOW);
        assert_eq!(
            next["refreshToken"], "r1",
            "the server kept the refresh token"
        );
        assert_eq!(next["refreshTokenExpiresAt"], NOW + 10 * DAY);

        for had in [json!(null), json!(2), json!(NOW + 11 * 365 * DAY)] {
            let mut undated = parked.clone();
            undated["refreshTokenExpiresAt"] = had.clone();
            if had.is_null() {
                undated
                    .as_object_mut()
                    .unwrap()
                    .remove("refreshTokenExpiresAt");
            }
            let next = renewed(&undated, &fresh(Some(30)), NOW);
            assert!(next.get("refreshTokenExpiresAt").is_none(), "{had}: {next}");
        }
    }

    #[test]
    fn only_a_login_whose_two_tokens_are_empty_strings_is_emptied() {
        let holds = |oauth: Value| emptied(&json!({ "claudeAiOauth": oauth }));
        assert!(holds(
            json!({"accessToken": "", "refreshToken": "", "expiresAt": 0})
        ));
        for other in [
            json!({"accessToken": "a", "refreshToken": ""}),
            json!({"accessToken": "", "refreshToken": "r"}),
            json!({"accessToken": ""}),
            json!({}),
            json!(null),
            json!("a string"),
        ] {
            assert!(!holds(other.clone()), "{other}");
        }
        assert!(!emptied(&json!({"mcpOAuth": {}})), "what `/logout` leaves");
        assert!(!emptied(&json!(["claudeAiOauth"])));
    }

    #[test]
    fn a_credential_with_no_refresh_token_fingerprints_to_nothing_rather_than_panicking() {
        assert_eq!(fingerprint_of(&json!({"accessToken": "a"})), "");
        assert_eq!(
            fingerprint_of(&json!({"accessToken": "", "refreshToken": ""})),
            ""
        );
    }
}
