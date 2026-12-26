//! The push gateway's wire, as a phone speaks it (the platform repo's
//! `apps/push`, contract v1): JSON over HTTPS, the device's secret as a bearer
//! token.
//!
//! The calls take a [`Transport`] so the paths, bodies and status handling
//! are the same against the real gateway ([`Http`]) and a test's stand-in.

use std::time::Duration;

use serde_json::{Value, json};

/// How long one gateway request may take, headers and body.
const TIMEOUT: Duration = Duration::from_secs(20);

/// The most of an answer that is read: ids and secrets are a few dozen
/// bytes.
const MAX_REPLY: u64 = 64 * 1024;

/// An HTTP method the gateway's device calls use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
	/// `POST`.
	Post,
	/// `PUT`.
	Put,
	/// `DELETE`.
	Delete,
}

/// One request to the gateway.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
	/// The method.
	pub method: Method,
	/// The whole URL.
	pub url:    String,
	/// The secret sent as `Authorization: Bearer`, if the call has one.
	pub bearer: Option<String>,
	/// The JSON body, if the call has one.
	pub body:   Option<Value>,
}

impl std::fmt::Debug for Request {
	/// Without the secret and the body (a push token), which no log may
	/// hold.
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Request")
			.field("method", &self.method)
			.field("url", &self.url)
			.finish_non_exhaustive()
	}
}

/// The gateway's answer to a [`Request`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
	/// The HTTP status.
	pub status: u16,
	/// The body.
	pub body:   Vec<u8>,
}

/// What carries a [`Request`] to the gateway.
pub trait Transport {
	/// Sends `request` and reads the answer, whatever its status.
	///
	/// # Errors
	/// The gateway could not be reached or its answer not read.
	fn send(&mut self, request: &Request) -> Result<Reply, String>;
}

/// Why a gateway call did not go through.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GatewayError {
	/// The gateway no longer knows the device, or its secret: `404`, `410`
	/// (the push service reported the token dead) or `401`. Trying again
	/// cannot help; registering anew does.
	#[error("{}", stencil_i18n::tr!("cli.push_gateway.error_gone"))]
	Gone,
	/// Anything else (unreachable, rate limited, its own failure): the same
	/// call may go through later.
	#[error("{0}")]
	Unavailable(String),
}

/// An id and its secret, as the gateway hands out for a new device or
/// grant.
#[derive(Clone, PartialEq, Eq)]
pub struct Made {
	/// The id.
	pub id:     String,
	/// The secret that goes with it.
	pub secret: String,
}

/// Why a gateway setting cannot be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OriginError {
	/// It is not a URL with a host.
	#[error("{}", stencil_i18n::tr!("cli.push_gateway.error_not_url", detail = _0.as_str()))]
	NotUrl(String),
	/// Its scheme would send the device's secrets in the clear.
	#[error("{}", stencil_i18n::tr!("cli.push_gateway.error_insecure"))]
	Insecure,
	/// It names more than an origin (credentials, a query or a fragment).
	#[error("{}", stencil_i18n::tr!("cli.push_gateway.error_not_origin"))]
	NotOrigin,
}

/// The gateway origin `setting` names (`Settings::push_gateway`; `None`:
/// Tern's own, [`super::GATEWAY`]), without a trailing slash.
///
/// As a host checks the gateway a phone hands it: `https://`, or `http://`
/// for `127.0.0.1` and `localhost` only (a test's gateway on this machine).
///
/// # Errors
/// See [`OriginError`].
pub fn origin(setting: Option<&str>) -> Result<String, OriginError> {
	let text = setting.map_or(super::GATEWAY, str::trim);
	let url = url::Url::parse(text).map_err(|_| OriginError::NotUrl(text.to_owned()))?;
	let host = url
		.host_str()
		.ok_or_else(|| OriginError::NotUrl(text.to_owned()))?;
	match url.scheme() {
		"https" => {},
		"http" if matches!(host, "127.0.0.1" | "localhost") => {},
		"http" => return Err(OriginError::Insecure),
		_ => return Err(OriginError::NotUrl(text.to_owned())),
	}
	if !url.username().is_empty()
		|| url.password().is_some()
		|| url.query().is_some()
		|| url.fragment().is_some()
	{
		return Err(OriginError::NotOrigin);
	}
	Ok(text.trim_end_matches('/').to_owned())
}

#[cfg(any(test, target_env = "ohos"))]
fn approved_gateway(setting: Option<&str>, pinned: Option<&str>) -> Option<String> {
	let pin = pinned?;
	let url = url::Url::parse(pin).ok()?;
	(url.scheme() == "https" && url.origin().ascii_serialization() == pin && setting == Some(pin))
		.then(|| pin.to_owned())
}

#[cfg(target_env = "ohos")]
const PINNED: Option<&str> = option_env!("TERN_OHOS_PUSH_GATEWAY");

#[cfg(target_env = "ohos")]
pub(crate) const LOCAL_HOST_KEY: Option<&str> = option_env!("TERN_OHOS_LOCAL_HOST_KEY");

#[cfg(target_env = "ohos")]
const LOCAL_CA: Option<&str> = option_env!("TERN_OHOS_LOCAL_CA");

#[cfg(target_env = "ohos")]
pub(crate) fn configured_gateway() -> Option<String> {
	if LOCAL_HOST_KEY.is_some() != LOCAL_CA.is_some() {
		return None;
	}
	approved_gateway(PINNED, PINNED)
}

#[cfg(target_env = "ohos")]
static BUNDLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(target_env = "ohos")]
#[unsafe(no_mangle)]
unsafe extern "C" fn tern_ohos_push_enabled(bundle: *const std::ffi::c_char) -> bool {
	if bundle.is_null() || configured_gateway().is_none() {
		return false;
	}
	// SAFETY: EntryAbility lends its terminated bundle name for the duration of
	// this call.
	let Ok(name) = unsafe { std::ffi::CStr::from_ptr(bundle) }.to_str() else {
		return false;
	};
	!name.is_empty() && BUNDLE.get_or_init(|| name.to_owned()) == name
}

#[cfg(target_env = "ohos")]
pub(crate) fn bundle() -> String {
	BUNDLE.get().cloned().unwrap_or_default()
}

#[cfg(target_env = "ohos")]
pub(crate) fn device_origin(setting: Option<&str>) -> Result<String, String> {
	approved_gateway(setting, PINNED)
		.filter(|_| BUNDLE.get().is_some())
		.ok_or_else(|| stencil_platform::HostError::Unsupported.to_string())
}

#[cfg(not(target_env = "ohos"))]
pub(crate) fn device_origin(setting: Option<&str>) -> Result<String, String> {
	origin(setting).map_err(|e| e.to_string())
}

/// Registers this device (`POST /v1/devices`): its id and secret.
///
/// # Errors
/// See [`GatewayError`].
pub fn register(
	net: &mut impl Transport,
	origin: &str,
	platform: &str,
	env: &str,
	bundle: &str,
	token: &str,
) -> Result<Made, GatewayError> {
	let body = json!({
		"platform": platform,
		"env": env,
		"bundle": bundle,
		"alert_token": token,
	});
	let reply = call(net, Method::Post, format!("{origin}/v1/devices"), None, Some(body))?;
	made(&reply, "device")
}

/// Tells the gateway the device's new push token
/// (`PUT /v1/devices/{device}`).
///
/// # Errors
/// See [`GatewayError`].
pub fn retoken(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	token: &str,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}");
	call(net, Method::Put, url, Some(secret), Some(json!({ "alert_token": token }))).map(drop)
}

/// Deletes the device and its grants (`DELETE /v1/devices/{device}`).
///
/// # Errors
/// See [`GatewayError`].
pub fn unregister(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}");
	call(net, Method::Delete, url, Some(secret), None).map(drop)
}

/// Mints a grant for a host (`POST /v1/devices/{device}/grants`): its id
/// and secret.
///
/// # Errors
/// See [`GatewayError`].
pub fn mint(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
) -> Result<Made, GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/grants");
	let reply = call(net, Method::Post, url, Some(secret), Some(json!({})))?;
	made(&reply, "grant")
}

/// Renews a private gateway grant. Only a missing or expired grant needs
/// replacing.
pub(super) fn renew(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	grant: &str,
) -> Result<bool, GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/grants/{grant}");
	let reply = send(net, Method::Put, url, Some(secret), Some(json!({})))?;
	match reply.status {
		204 => Ok(true),
		404 | 410 => Ok(false),
		_ => Err(unavailable(&reply)),
	}
}

/// Deletes a grant (`DELETE /v1/devices/{device}/grants/{grant}`).
///
/// # Errors
/// See [`GatewayError`].
pub fn end(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	grant: &str,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/grants/{grant}");
	call(net, Method::Delete, url, Some(secret), None).map(drop)
}

/// Tells the gateway the token that starts this device's live activities
/// by push, or with `None` that it has none
/// (`PUT /v1/devices/{device}/activity`).
///
/// # Errors
/// See [`GatewayError`].
pub fn start_token(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	token: Option<&str>,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/activity");
	call(net, Method::Put, url, Some(secret), Some(json!({ "start_token": token }))).map(drop)
}

/// Tells the gateway the token that updates the running live activity of
/// grant `grant`'s host, or with `None` that none runs
/// (`PUT /v1/devices/{device}/grants/{grant}/activity`).
///
/// # Errors
/// See [`GatewayError`].
pub fn activity_token(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	grant: &str,
	token: Option<&str>,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/grants/{grant}/activity");
	call(net, Method::Put, url, Some(secret), Some(json!({ "token": token }))).map(drop)
}

/// Queues `sealed`, an answer from a live activity's button, for the host
/// that holds grant `grant` (`POST
/// /v1/devices/{device}/grants/{grant}/answers`). The host takes it within
/// a minute or it is dropped.
///
/// # Errors
/// See [`GatewayError`]; [`GatewayError::Gone`] also when the gateway does
/// not know the grant.
pub fn answer(
	net: &mut impl Transport,
	origin: &str,
	device: &str,
	secret: &str,
	grant: &str,
	sealed: &str,
) -> Result<(), GatewayError> {
	let url = format!("{origin}/v1/devices/{device}/grants/{grant}/answers");
	call(net, Method::Post, url, Some(secret), Some(json!({ "sealed": sealed }))).map(drop)
}

fn send(
	net: &mut impl Transport,
	method: Method,
	url: String,
	bearer: Option<&str>,
	body: Option<Value>,
) -> Result<Reply, GatewayError> {
	let request = Request { method, url, bearer: bearer.map(str::to_owned), body };
	let reply = net.send(&request).map_err(GatewayError::Unavailable)?;
	tracing::debug!(method = ?method, status = reply.status, "push gateway answered");
	Ok(reply)
}

fn unavailable(reply: &Reply) -> GatewayError {
	GatewayError::Unavailable(stencil_i18n::tr!(
		"cli.push_gateway.the_push_gateway_answered",
		status = stencil_i18n::Arg::display(&reply.status),
		value_2 = stencil_i18n::Arg::display(
			&(code(&reply.body).map_or_default(|code| format!(" ({code})")))
		),
	))
}

/// Sends one call and sorts its status: a `2xx` answer, the device gone, or
/// worth another try.
fn call(
	net: &mut impl Transport,
	method: Method,
	url: String,
	bearer: Option<&str>,
	body: Option<Value>,
) -> Result<Reply, GatewayError> {
	let reply = send(net, method, url, bearer, body)?;
	match reply.status {
		200..300 => Ok(reply),
		// A registration has no device yet for these to be about.
		401 | 404 | 410 if bearer.is_some() => Err(GatewayError::Gone),
		_ => Err(unavailable(&reply)),
	}
}

/// The `error` code of a gateway error body.
fn code(body: &[u8]) -> Option<String> {
	let json: Value = serde_json::from_slice(body).ok()?;
	json.get("error")?.as_str().map(str::to_owned)
}

/// The id under `key` and the secret of a `201` body.
fn made(reply: &Reply, key: &str) -> Result<Made, GatewayError> {
	let json: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
	let text = |key: &str| {
		json
			.get(key)
			.and_then(Value::as_str)
			.filter(|text| !text.is_empty())
			.map(str::to_owned)
	};
	match (text(key), text("secret")) {
		(Some(id), Some(secret)) => Ok(Made { id, secret }),
		_ => Err(GatewayError::Unavailable(stencil_i18n::tr!(
			"cli.push_gateway.the_push_gateway_s_answer_names_no",
			key = stencil_i18n::Arg::display(&key),
		))),
	}
}

/// The gateway over HTTPS: rustls with the platform's trust store, one
/// request within 20 s, redirects not followed.
pub struct Http(ureq::Agent);

impl std::fmt::Debug for Http {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("Http")
	}
}

impl Default for Http {
	fn default() -> Self {
		use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
		let roots = RootCerts::PlatformVerifier;
		#[cfg(target_env = "ohos")]
		let roots = match LOCAL_CA {
			Some(pem) => RootCerts::from(ureq::tls::Certificate::from_pem(pem.as_bytes()).ok()),
			None => roots,
		};
		let tls = TlsConfig::builder()
			.provider(TlsProvider::Rustls)
			.root_certs(roots)
			.build();
		let config = ureq::Agent::config_builder()
			.tls_config(tls)
			.timeout_global(Some(TIMEOUT))
			.http_status_as_error(false)
			.max_redirects(0)
			.user_agent(format!("Tern/{}", crate::VERSION))
			.build();
		let agent = stencil_thread::ureq::agent(config);
		Self(agent)
	}
}

impl Transport for Http {
	fn send(&mut self, request: &Request) -> Result<Reply, String> {
		let _span = tracing::debug_span!("push_http").entered();
		let bearer = request
			.bearer
			.as_ref()
			.map(|secret| format!("Bearer {secret}"));
		let answer = match request.method {
			Method::Delete => {
				let mut call = self.0.delete(request.url.as_str());
				if let Some(bearer) = &bearer {
					call = call.header("Authorization", bearer.as_str());
				}
				call.call()
			},
			Method::Post | Method::Put => {
				let mut call = if request.method == Method::Post {
					self.0.post(request.url.as_str())
				} else {
					self.0.put(request.url.as_str())
				};
				call = call.header("Content-Type", stencil_filetype::mime::APPLICATION_JSON);
				if let Some(bearer) = &bearer {
					call = call.header("Authorization", bearer.as_str());
				}
				let body = request.body.as_ref().map_or_default(Value::to_string);
				call.send(body)
			},
		};
		let mut response = answer.map_err(|e| {
			stencil_i18n::tr!(
				"cli.push_gateway.could_not_reach_the_push_gateway",
				e = stencil_i18n::Arg::display(&e),
			)
		})?;
		let status = response.status().as_u16();
		let body = response
			.body_mut()
			.with_config()
			.limit(MAX_REPLY)
			.read_to_vec()
			.map_err(|e| {
				stencil_i18n::tr!(
					"cli.push_gateway.could_not_read_the_push_gateway_s",
					e = stencil_i18n::Arg::display(&e),
				)
			})?;
		Ok(Reply { status, body })
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn harmony_requires_explicit_consent_to_the_exact_https_origin() {
		let pin = Some("https://push.example.org");
		assert_eq!(approved_gateway(pin, pin).as_deref(), pin);
		assert_eq!(approved_gateway(None, pin), None);
		assert_eq!(approved_gateway(pin, None), None);
		assert_eq!(approved_gateway(Some("https://push.example.org.evil.test"), pin), None);
		for invalid in [
			"http://localhost",
			"https://user@push.example.org",
			"https://push.example.org/path",
			"https://push.example.org?x",
		] {
			assert_eq!(approved_gateway(Some(invalid), Some(invalid)), None);
		}
	}

	#[test]
	fn a_gateway_is_https_or_plain_http_on_this_machine_only() {
		assert_eq!(origin(None).as_deref(), Ok("https://push.stencil.so"));
		for (setting, taken) in [
			(" https://push.example.org/ ", "https://push.example.org"),
			("https://example.org/push", "https://example.org/push"),
			("http://127.0.0.1:8787", "http://127.0.0.1:8787"),
			("http://localhost:8787/", "http://localhost:8787"),
		] {
			assert_eq!(origin(Some(setting)).as_deref(), Ok(taken), "{setting:?}");
		}
		assert_eq!(origin(Some("http://push.example.org")), Err(OriginError::Insecure));
		assert_eq!(origin(Some("http://127.0.0.1.example.org")), Err(OriginError::Insecure));
		assert_eq!(origin(Some("https://user:pw@example.org")), Err(OriginError::NotOrigin));
		assert_eq!(origin(Some("https://example.org/?x=1")), Err(OriginError::NotOrigin));
		for bad in ["", "push.example.org", "ftp://example.org", "https://"] {
			assert_eq!(origin(Some(bad)), Err(OriginError::NotUrl(bad.to_owned())), "{bad:?}");
		}
	}

	/// A transport that keeps what it is sent and answers `204`.
	#[derive(Default)]
	struct Kept(Vec<Request>);

	impl Transport for Kept {
		fn send(&mut self, request: &Request) -> Result<Reply, String> {
			self.0.push(request.clone());
			Ok(Reply { status: 204, body: Vec::new() })
		}
	}

	#[test]
	fn activity_tokens_and_answers_go_to_their_paths_with_the_devices_secret() {
		let mut net = Kept::default();
		start_token(&mut net, "https://g", "d1", "ds", Some("80af")).expect("sent");
		start_token(&mut net, "https://g", "d1", "ds", None).expect("cleared");
		activity_token(&mut net, "https://g", "d1", "ds", "g2", Some("80b0")).expect("sent");
		activity_token(&mut net, "https://g", "d1", "ds", "g2", None).expect("cleared");
		answer(&mut net, "https://g", "d1", "ds", "g2", "c2VhbGVk").expect("queued");
		let sent = |method, path: &str, body| Request {
			method,
			url: format!("https://g/v1/devices/d1{path}"),
			bearer: Some(String::from("ds")),
			body: Some(body),
		};
		assert_eq!(net.0, [
			sent(Method::Put, "/activity", json!({ "start_token": "80af" })),
			sent(Method::Put, "/activity", json!({ "start_token": null })),
			sent(Method::Put, "/grants/g2/activity", json!({ "token": "80b0" })),
			sent(Method::Put, "/grants/g2/activity", json!({ "token": null })),
			sent(Method::Post, "/grants/g2/answers", json!({ "sealed": "c2VhbGVk" })),
		]);
	}

	/// A transport that answers every request with one status and body.
	struct Fixed(u16, &'static str);

	impl Transport for Fixed {
		fn send(&mut self, _: &Request) -> Result<Reply, String> {
			Ok(Reply { status: self.0, body: self.1.as_bytes().to_vec() })
		}
	}

	#[test]
	fn only_no_content_confirms_private_grant_renewal() {
		let attempt = |status| renew(&mut Fixed(status, ""), "https://g", "d", "s", "x");
		assert_eq!(attempt(204), Ok(true));
		for status in [404, 410] {
			assert_eq!(attempt(status), Ok(false));
		}
		for status in [200, 202, 401, 403, 429, 503] {
			assert!(matches!(attempt(status), Err(GatewayError::Unavailable(_))), "{status}");
		}
	}

	#[test]
	fn statuses_sort_into_gone_and_worth_another_try() {
		let call = |status, body| end(&mut Fixed(status, body), "https://g", "d", "s", "x");
		assert_eq!(call(204, ""), Ok(()));
		for status in [401, 404, 410] {
			assert_eq!(call(status, "{}"), Err(GatewayError::Gone), "{status}");
		}
		for status in [400, 409, 429, 500, 502, 503] {
			assert!(matches!(call(status, "{}"), Err(GatewayError::Unavailable(_))), "{status}");
		}
		// Registering has no device yet that could be gone.
		let sign_up =
			|status, body| register(&mut Fixed(status, body), "https://g", "ios", "sandbox", "b", "t");
		assert!(matches!(sign_up(404, "{}"), Err(GatewayError::Unavailable(_))));
		assert!(
			matches!(sign_up(201, r#"{"device":"d"}"#), Err(GatewayError::Unavailable(_))),
			"an answer without a secret"
		);
		// An answer is queued (`202`), has no grant to go to, or may go later.
		let reply = |status| answer(&mut Fixed(status, "{}"), "https://g", "d", "s", "x", "c2VhbGVk");
		assert_eq!(reply(202), Ok(()));
		assert_eq!(reply(404), Err(GatewayError::Gone), "the grant is unknown");
		for status in [413, 429, 500] {
			assert!(matches!(reply(status), Err(GatewayError::Unavailable(_))), "{status}");
		}
		let clear = |status| start_token(&mut Fixed(status, "{}"), "https://g", "d", "s", None);
		assert_eq!(clear(204), Ok(()));
		assert_eq!(clear(404), Err(GatewayError::Gone));
		assert!(matches!(clear(400), Err(GatewayError::Unavailable(_))));
	}
}
