//! `AuthProvider`: the credentials a `RestClient` sends, as headers.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::component::ComponentBase;
use ccl::db::memory::{Json, parse_json};
use ccl::prelude::*;

ccl::ccl_enum! {
    /// How requests are authenticated.
    pub enum AuthKind {
        None => "akNone",
        /// `Authorization: Basic` from `UserName` and `Password`.
        Basic => "akBasic",
        /// `Authorization: Bearer` with `Token`.
        Bearer => "akBearer",
        /// `Token` in the header `HeaderName` (default `X-API-Key`).
        ApiKey => "akApiKey",
        /// OAuth 2 client credentials: a token fetched from `TokenUrl` with
        /// `ClientId`, `ClientSecret` and `Scope`, kept until it expires.
        OAuth2 => "akOAuth2",
    }
}

/// Standard base64 (RFC 4648), padded.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// What a request needs to authenticate itself: cheap to clone, `Send`, so
/// the worker thread can fetch an OAuth token without the UI.
#[derive(Clone)]
pub struct AuthResolver {
    kind: AuthKind,
    user: String,
    password: String,
    token: String,
    header_name: String,
    token_url: String,
    client_id: String,
    client_secret: String,
    scope: String,
    cache: Arc<Mutex<Option<(String, Instant)>>>,
}

/// The secrets stay out of logs: only the kind and where tokens come from.
impl std::fmt::Debug for AuthResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthResolver")
            .field("kind", &self.kind)
            .field("user", &self.user)
            .field("token_url", &self.token_url)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

impl AuthResolver {
    /// The headers to add to a request.
    pub fn headers(&self) -> Result<Vec<(String, String)>, String> {
        Ok(match self.kind {
            AuthKind::None => Vec::new(),
            AuthKind::Basic => vec![(
                "Authorization".into(),
                format!(
                    "Basic {}",
                    base64(format!("{}:{}", self.user, self.password).as_bytes())
                ),
            )],
            AuthKind::Bearer => vec![("Authorization".into(), format!("Bearer {}", self.token))],
            AuthKind::ApiKey => vec![(
                if self.header_name.is_empty() {
                    "X-API-Key".into()
                } else {
                    self.header_name.clone()
                },
                self.token.clone(),
            )],
            AuthKind::OAuth2 => vec![(
                "Authorization".into(),
                format!("Bearer {}", self.oauth_token()?),
            )],
        })
    }

    /// Whether this sends a key header (EXT-22: redirects are not followed then).
    pub fn is_api_key(&self) -> bool {
        matches!(self.kind, AuthKind::ApiKey)
    }

    fn oauth_token(&self) -> Result<String, String> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, until)) = cache.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        // EXT-22: the client secret is not sent in clear text (a local server is fine).
        let url = self.token_url.to_ascii_lowercase();
        let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
            .iter()
            .any(|p| {
                url.strip_prefix(p)
                    .is_some_and(|r| r.is_empty() || r.starts_with([':', '/', '?']))
            });
        if !url.starts_with("https://") && !local {
            return Err(
                "TokenUrl must be https (the client secret would be sent in clear text)".into(),
            );
        }
        let mut form = vec![
            ("grant_type", "client_credentials"),
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
        ];
        if !self.scope.is_empty() {
            form.push(("scope", self.scope.as_str()));
        }
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        let body = match agent.post(&self.token_url).send_form(&form) {
            Ok(r) => r.into_string().map_err(|e| e.to_string())?,
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("the token server answered HTTP {code}"));
            }
            Err(e) => return Err(e.to_string()),
        };
        let (token, secs) = parse_token(&body)?;
        // Renewed half a minute early.
        *cache = Some((
            token.clone(),
            Instant::now()
                .checked_add(Duration::from_secs(secs.saturating_sub(30)))
                .unwrap_or_else(Instant::now),
        ));
        Ok(token)
    }
}

/// `access_token` and `expires_in` (seconds; 3600 when absent) of a token answer.
pub fn parse_token(body: &str) -> Result<(String, u64), String> {
    let Json::Obj(m) = parse_json(body)? else {
        return Err("the token answer is not a JSON object".into());
    };
    let get = |k: &str| m.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    let Some(Json::Str(token)) = get("access_token") else {
        return Err("the token answer has no access_token".into());
    };
    let secs = match get("expires_in") {
        Some(Json::Int(i)) => (*i).max(0) as u64,
        Some(Json::Num(f)) => f.max(0.0) as u64,
        _ => 3600,
    };
    // EXT-23: never longer than a year (keeps `Instant + Duration` from overflowing).
    Ok((token.clone(), secs.min(365 * 24 * 3600)))
}

/// `AuthProvider`: set `Kind` and its credentials, then point a
/// `RestClient`'s `Auth` at it.
pub struct AuthProvider {
    base: ComponentBase,
    pub kind: AuthKind,
    pub user_name: String,
    pub password: String,
    pub token: String,
    pub header_name: String,
    pub token_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub scope: String,
    cache: Arc<Mutex<Option<(String, Instant)>>>,
}

impl std::fmt::Debug for AuthProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AuthProvider({})", self.kind)
    }
}

impl Default for AuthProvider {
    fn default() -> Self {
        AuthProvider {
            base: ComponentBase::default(),
            kind: AuthKind::None,
            user_name: String::new(),
            password: String::new(),
            token: String::new(),
            header_name: "X-API-Key".into(),
            token_url: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            scope: String::new(),
            cache: Arc::default(),
        }
    }
}

ccl::impl_component!(AuthProvider, class = "AuthProvider", base = base);
impl Component for AuthProvider {}

impl AuthProvider {
    /// What a request thread needs (see [`AuthResolver`]).
    pub fn resolver(&self) -> AuthResolver {
        AuthResolver {
            kind: self.kind,
            user: self.user_name.clone(),
            password: self.password.clone(),
            token: self.token.clone(),
            header_name: self.header_name.clone(),
            token_url: self.token_url.clone(),
            client_id: self.client_id.clone(),
            client_secret: self.client_secret.clone(),
            scope: self.scope.clone(),
            cache: self.cache.clone(),
        }
    }
    /// Forgets the OAuth token: the next request fetches a new one.
    pub fn clear_token(&mut self) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

ccl::published! {
    impl AuthProvider {
        @base base;
        Kind: Ident (kind);
        UserName: Str (user_name);
        Password: Str (password);
        Token: Str (token);
        HeaderName: Str (header_name);
        TokenUrl: Str (token_url);
        ClientId: Str (client_id);
        ClientSecret: Str (client_secret);
        Scope: Str (scope);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_rfc4648_vectors() {
        assert_eq!(
            base64(b"Aladdin:open sesame"),
            "QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn each_auth_kind_adds_its_request_header() {
        let mut a = AuthProvider {
            kind: AuthKind::Basic,
            user_name: "Aladdin".into(),
            password: "open sesame".into(),
            ..AuthProvider::default()
        };
        assert_eq!(
            a.resolver().headers().unwrap(),
            vec![(
                "Authorization".to_string(),
                "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==".to_string()
            )]
        );
        a.kind = AuthKind::Bearer;
        a.token = "t0k".into();
        assert_eq!(a.resolver().headers().unwrap()[0].1, "Bearer t0k");
        a.kind = AuthKind::ApiKey;
        assert_eq!(
            a.resolver().headers().unwrap(),
            vec![("X-API-Key".to_string(), "t0k".to_string())]
        );
        a.kind = AuthKind::None;
        assert!(a.resolver().headers().unwrap().is_empty());
    }

    #[test]
    fn a_clear_text_token_url_is_refused() {
        // EXT-22
        let a = AuthProvider {
            kind: AuthKind::OAuth2,
            token_url: "http://example.org/token".into(),
            ..AuthProvider::default()
        };
        assert!(a.resolver().headers().unwrap_err().contains("https"));
    }

    #[test]
    fn token_endpoint_answers_are_parsed() {
        assert_eq!(
            parse_token(r#"{"access_token":"abc","token_type":"bearer","expires_in":120}"#),
            Ok(("abc".to_string(), 120))
        );
        assert_eq!(
            parse_token(r#"{"access_token":"abc"}"#),
            Ok(("abc".to_string(), 3600))
        );
        assert!(parse_token(r#"{"error":"invalid_client"}"#).is_err());
        assert!(parse_token("[]").is_err());
        assert_eq!(
            parse_token(r#"{"access_token":"a","expires_in":1e300}"#),
            Ok(("a".to_string(), 31_536_000))
        );
    }
}
