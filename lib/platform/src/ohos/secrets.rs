//! Native Asset holds local credentials and per-service keys on `HarmonyOS`.

use std::{ffi::c_void, slice};

use aes_gcm::{
	Aes256Gcm, KeyInit,
	aead::{Aead, Payload},
};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::HostError;

const MAX_BLOB: usize = 1024;
const CREDENTIAL_VERSION: u8 = 1;

const SECRET: u32 = 0x3000_0001;
const ALIAS: u32 = 0x3000_0002;
const ACCESSIBILITY: u32 = 0x2000_0003;
const SYNC_TYPE: u32 = 0x2000_0010;
const RETURN_TYPE: u32 = 0x2000_0040;
const CONFLICT_RESOLUTION: u32 = 0x2000_0044;

const DEVICE_FIRST_UNLOCKED: u32 = 1;
const SYNC_NEVER: u32 = 0;
const RETURN_ALL: u32 = 0;
const OVERWRITE: u32 = 0;
const THROW_ERROR: u32 = 1;

const PERMISSION_DENIED: i32 = 201;
const NOT_FOUND: i32 = 24_000_002;
const DUPLICATED: i32 = 24_000_003;
const ACCESS_DENIED: i32 = 24_000_004;
const STATUS_MISMATCH: i32 = 24_000_005;
const UNSUPPORTED: i32 = 24_000_017;

#[repr(C)]
#[derive(Clone, Copy)]
struct Blob {
	size: u32,
	data: *const u8,
}

#[repr(C)]
union Value {
	number: u32,
	blob:   Blob,
}

#[repr(C)]
struct Attr {
	tag:   u32,
	value: Value,
}

impl Attr {
	const fn number(tag: u32, number: u32) -> Self {
		Self { tag, value: Value { number } }
	}

	const fn bytes(tag: u32, bytes: &[u8]) -> Self {
		let blob = Blob { size: bytes.len() as u32, data: bytes.as_ptr() };
		Self { tag, value: Value { blob } }
	}
}

#[repr(C)]
#[derive(Default)]
struct ResultSet {
	count:   u32,
	results: *mut c_void,
}

impl ResultSet {
	fn secret(&self) -> Result<&[u8], HostError> {
		if self.count != 1 || self.results.is_null() {
			return Err(invalid());
		}
		// SAFETY: self owns the single result and its attributes.
		let attr =
			unsafe { OH_Asset_ParseAttr(self.results, SECRET).as_ref() }.ok_or_else(invalid)?;
		if attr.tag != SECRET {
			return Err(invalid());
		}
		// SAFETY: ASSET_TAG_SECRET selects the blob member of Asset_Value.
		let blob = unsafe { attr.value.blob };
		if blob.data.is_null() || !(1..=MAX_BLOB).contains(&(blob.size as usize)) {
			return Err(invalid());
		}
		// SAFETY: the result set owns these bytes for the lifetime of the borrow.
		Ok(unsafe { slice::from_raw_parts(blob.data, blob.size as usize) })
	}
}

impl Drop for ResultSet {
	fn drop(&mut self) {
		if !self.results.is_null() {
			// SAFETY: the set owns the results and all attributes have expired.
			unsafe { OH_Asset_FreeResultSet(self) };
		}
	}
}

#[link(name = "asset_ndk.z")]
unsafe extern "C" {
	fn OH_Asset_Add(attrs: *const Attr, count: u32) -> i32;
	fn OH_Asset_Remove(query: *const Attr, count: u32) -> i32;
	fn OH_Asset_Query(query: *const Attr, count: u32, results: *mut ResultSet) -> i32;
	fn OH_Asset_ParseAttr(result: *const c_void, tag: u32) -> *const Attr;
	fn OH_Asset_FreeResultSet(results: *mut ResultSet);
}

fn failure(status: i32) -> HostError {
	match status {
		PERMISSION_DENIED | ACCESS_DENIED | STATUS_MISMATCH => {
			HostError::Locked(format!("Asset ({status})"))
		},
		UNSUPPORTED => HostError::Unsupported,
		_ => HostError::Failed(format!("Asset ({status})")),
	}
}

fn invalid() -> HostError {
	HostError::Failed(stencil_i18n::tr!("secret_error.no_data").into_owned())
}

struct Asset([u8; 32]);

enum Item<'a> {
	Key,
	Account(&'a str),
}

impl Asset {
	fn new(service: &str, item: Item<'_>) -> Self {
		// Keep the key alias distinct even from an empty account.
		let mut hash = Sha256::new();
		hash.update((service.len() as u64).to_be_bytes());
		hash.update(service);
		if let Item::Account(account) = item {
			hash.update([1]);
			hash.update(account);
		}
		Self(hash.finalize().into())
	}

	fn read(&self) -> Result<Option<Vec<u8>>, HostError> {
		let query = [Attr::bytes(ALIAS, &self.0), Attr::number(RETURN_TYPE, RETURN_ALL)];
		let mut set = ResultSet::default();
		// SAFETY: the alias outlives the query and set is writable.
		match unsafe { OH_Asset_Query(query.as_ptr(), query.len() as u32, &mut set) } {
			0 => {},
			NOT_FOUND => return Ok(None),
			status => return Err(failure(status)),
		}
		Ok(Some(set.secret()?.to_vec()))
	}

	fn add(&self, secret: &[u8], conflict: u32) -> i32 {
		let attrs = [
			Attr::bytes(ALIAS, &self.0),
			Attr::bytes(SECRET, secret),
			Attr::number(ACCESSIBILITY, DEVICE_FIRST_UNLOCKED),
			Attr::number(SYNC_TYPE, SYNC_NEVER),
			Attr::number(CONFLICT_RESOLUTION, conflict),
		];
		// SAFETY: both buffers outlive the read-only call.
		unsafe { OH_Asset_Add(attrs.as_ptr(), attrs.len() as u32) }
	}
}

/// Reads a credential, including an empty one.
pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, HostError> {
	let Some(mut value) = Asset::new(service, Item::Account(account)).read()? else {
		return Ok(None);
	};
	if value.pop() != Some(CREDENTIAL_VERSION) {
		value.zeroize();
		return Err(invalid());
	}
	Ok(Some(value))
}

/// Stores a credential, replacing any previous value.
pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), HostError> {
	if secret.len() >= MAX_BLOB {
		return Err(HostError::Failed(format!(
			"Asset stores at most {} credential bytes",
			MAX_BLOB - 1
		)));
	}
	// The version keeps the blob nonempty even for an empty credential.
	let mut value = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
	value.extend_from_slice(secret);
	value.push(CREDENTIAL_VERSION);
	match Asset::new(service, Item::Account(account)).add(&value, OVERWRITE) {
		0 => Ok(()),
		status => Err(failure(status)),
	}
}

/// Removes the credential if present.
pub fn delete(service: &str, account: &str) -> Result<bool, HostError> {
	let asset = Asset::new(service, Item::Account(account));
	let alias = Attr::bytes(ALIAS, &asset.0);
	// SAFETY: the single alias remains valid for the call.
	match unsafe { OH_Asset_Remove(&alias, 1) } {
		0 => Ok(true),
		NOT_FOUND => Ok(false),
		status => Err(failure(status)),
	}
}

fn random(bytes: &mut [u8]) -> Result<(), HostError> {
	getrandom::fill(bytes).map_err(|err| HostError::Failed(err.to_string()))
}

fn foreign() -> HostError {
	HostError::Failed(stencil_i18n::tr!("secret_error.foreign").into_owned())
}

fn cipher(service: &str, create: bool) -> Result<Aes256Gcm, HostError> {
	let asset = Asset::new(service, Item::Key);
	let key = match asset.read()? {
		Some(key) => Zeroizing::new(key),
		None if create => {
			let mut key = Zeroizing::new(vec![0; 32]);
			random(&mut key)?;
			match asset.add(&key, THROW_ERROR) {
				0 => key,
				DUPLICATED => Zeroizing::new(asset.read()?.ok_or_else(foreign)?),
				status => return Err(failure(status)),
			}
		},
		None => return Err(foreign()),
	};
	Aes256Gcm::new_from_slice(&key).map_err(|_| foreign())
}

const VERSION: u8 = 1;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Seals a version 1 envelope with a fresh nonce and the service's key.
pub fn encrypt(service: &str, plain: &[u8]) -> Result<Vec<u8>, HostError> {
	let mut nonce = [0; NONCE_LEN];
	random(&mut nonce)?;
	let body = cipher(service, true)?
		.encrypt(&nonce.into(), Payload { msg: plain, aad: &[VERSION] })
		.map_err(|_| {
			HostError::Failed(stencil_i18n::tr!("secret_error.message_too_long").into_owned())
		})?;
	Ok([&[VERSION][..], &nonce, &body].concat())
}

/// Opens a version 1 envelope without creating a missing key.
pub fn decrypt(service: &str, sealed: &[u8]) -> Result<Vec<u8>, HostError> {
	let [VERSION, rest @ ..] = sealed else {
		return Err(foreign());
	};
	let (nonce, body) = rest.split_first_chunk::<NONCE_LEN>().ok_or_else(foreign)?;
	if body.len() < TAG_LEN {
		return Err(foreign());
	}
	cipher(service, false)?
		.decrypt(nonce.into(), Payload { msg: body, aad: &[VERSION] })
		.map_err(|_| foreign())
}
