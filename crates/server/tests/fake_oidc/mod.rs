//! A stand-in for Rauthy: OIDC discovery, authorize, token and keys, signing
//! EdDSA ID tokens for whoever the test says logs in next.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use openidconnect::{
    AccessToken, Audience, AuthenticationMethodReference, EmptyAdditionalClaims,
    EmptyExtraTokenFields, EndUserEmail, IssuerUrl, JsonWebKeyId, Nonce, PrivateSigningKey,
    StandardClaims, SubjectIdentifier,
    core::{
        CoreEdDsaPrivateSigningKey, CoreIdToken, CoreIdTokenClaims, CoreIdTokenFields,
        CoreJsonWebKeySet, CoreJwsSigningAlgorithm, CoreTokenResponse, CoreTokenType,
    },
};
use sha2::{Digest, Sha256};

pub const CLIENT_ID: &str = "tablr";
pub const REDIRECT: &str = "http://localhost:8000/auth/callback";

/// Who the next login at the fake is, and how they proved it.
#[derive(Debug, Clone)]
pub struct Identity {
    pub sub: String,
    pub email: String,
    pub email_verified: bool,
    pub passkey: bool,
    /// Seconds before now that they authenticated.
    pub authenticated_ago: i64,
}

impl Identity {
    pub fn new(sub: &str, email: &str) -> Self {
        Self {
            sub: sub.into(),
            email: email.into(),
            email_verified: true,
            passkey: false,
            authenticated_ago: 0,
        }
    }
}

/// What the fake saw in the last authorize request.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub prompt: Option<String>,
    pub max_age: Option<String>,
    pub login_hint: Option<String>,
    pub ui_locales: Option<String>,
}

struct Pending {
    identity: Identity,
    nonce: String,
    challenge: String,
}

#[derive(Clone)]
pub struct Fake {
    pub issuer: String,
    next: Arc<Mutex<Option<Identity>>>,
    seen: Arc<Mutex<Seen>>,
    codes: Arc<Mutex<HashMap<String, Pending>>>,
    key: Arc<CoreEdDsaPrivateSigningKey>,
}

impl Fake {
    pub fn next_login(&self, who: Identity) {
        *self.next.lock().unwrap() = Some(who);
    }

    pub fn seen(&self) -> Seen {
        self.seen.lock().unwrap().clone()
    }
}

/// A fixed Ed25519 test key as PKCS#8 PEM, made here rather than kept in a
/// file: a 16-byte DER header, then the 32-byte seed.
fn test_key() -> CoreEdDsaPrivateSigningKey {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.extend([7u8; 32]);
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(der)
    );
    CoreEdDsaPrivateSigningKey::from_ed25519_pem(&pem, Some(JsonWebKeyId::new("test".into())))
        .unwrap()
}

/// Starts the fake on a free port.
pub async fn start() -> Fake {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}/auth/v1/", listener.local_addr().unwrap());
    let fake = Fake {
        issuer,
        next: Arc::default(),
        seen: Arc::default(),
        codes: Arc::default(),
        key: Arc::new(test_key()),
    };
    let app = Router::new()
        .route("/auth/v1/.well-known/openid-configuration", get(discovery))
        .route("/auth/v1/oidc/certs", get(keys))
        .route("/auth/v1/oidc/authorize", get(authorize))
        .route("/auth/v1/oidc/token", post(token))
        .with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    fake
}

async fn discovery(State(f): State<Fake>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "issuer": f.issuer,
        "authorization_endpoint": format!("{}oidc/authorize", f.issuer),
        "token_endpoint": format!("{}oidc/token", f.issuer),
        "jwks_uri": format!("{}oidc/certs", f.issuer),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["EdDSA"],
        "code_challenge_methods_supported": ["S256"],
        "claims_supported": ["sub", "email", "email_verified", "amr", "auth_time"],
    }))
}

async fn keys(State(f): State<Fake>) -> Json<CoreJsonWebKeySet> {
    Json(CoreJsonWebKeySet::new(vec![f.key.as_verification_key()]))
}

async fn authorize(State(f): State<Fake>, Query(q): Query<HashMap<String, String>>) -> Response {
    *f.seen.lock().unwrap() = Seen {
        prompt: q.get("prompt").cloned(),
        max_age: q.get("max_age").cloned(),
        login_hint: q.get("login_hint").cloned(),
        ui_locales: q.get("ui_locales").cloned(),
    };
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["redirect_uri"], REDIRECT);
    assert_eq!(q["code_challenge_method"], "S256");
    let Some(identity) = f.next.lock().unwrap().take() else {
        return (StatusCode::BAD_REQUEST, "no login prepared").into_response();
    };
    let code = format!("code-{}", q["state"].len() + f.codes.lock().unwrap().len());
    let code = format!("{code}-{}", q["nonce"]);
    f.codes.lock().unwrap().insert(
        code.clone(),
        Pending {
            identity,
            nonce: q["nonce"].clone(),
            challenge: q["code_challenge"].clone(),
        },
    );
    Redirect::to(&format!("{REDIRECT}?code={code}&state={}", q["state"])).into_response()
}

async fn token(State(f): State<Fake>, Form(q): Form<HashMap<String, String>>) -> Response {
    let Some(p) = f.codes.lock().unwrap().remove(&q["code"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid_grant" })),
        )
            .into_response();
    };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(q["code_verifier"].as_bytes()));
    assert_eq!(challenge, p.challenge, "PKCE");

    let now = chrono::Utc::now();
    let who = p.identity;
    let claims = CoreIdTokenClaims::new(
        IssuerUrl::new(f.issuer.clone()).unwrap(),
        vec![Audience::new(CLIENT_ID.into())],
        now + chrono::Duration::minutes(5),
        now,
        StandardClaims::new(SubjectIdentifier::new(who.sub))
            .set_email(Some(EndUserEmail::new(who.email)))
            .set_email_verified(Some(who.email_verified)),
        EmptyAdditionalClaims {},
    )
    .set_nonce(Some(Nonce::new(p.nonce)))
    .set_auth_time(Some(now - chrono::Duration::seconds(who.authenticated_ago)))
    .set_auth_method_refs(Some(vec![AuthenticationMethodReference::new(
        if who.passkey { "mfa" } else { "pwd" }.into(),
    )]));
    let id_token =
        CoreIdToken::new(claims, &*f.key, CoreJwsSigningAlgorithm::EdDsa, None, None).unwrap();
    Json(CoreTokenResponse::new(
        AccessToken::new("access".into()),
        CoreTokenType::Bearer,
        CoreIdTokenFields::new(Some(id_token), EmptyExtraTokenFields {}),
    ))
    .into_response()
}
