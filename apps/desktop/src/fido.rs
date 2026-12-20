//! YubiKey / FIDO2 security-key unlock, using the `hmac-secret` extension
//! (the same mechanism systemd-cryptsetup uses for LUKS).
//!
//! Enrolment makes a non-discoverable credential for relying party `pim`
//! (nothing is stored on the key except its normal credential counter), then
//! asks for the HMAC of a random salt with PIN + touch. That 32-byte secret
//! never leaves this process: the vault turns it into a key-encryption key
//! for a copy of the master key (see `pim_core::store::KeySlot`).
//!
//! Every call here blocks until the key is touched (or times out), so the UI
//! runs them on a worker thread.

use fido2_rs::assertion::AssertRequest;
use fido2_rs::credentials::{CoseType, Credential, Extensions, Opt};
use fido2_rs::device::{Device, DeviceList};
use pim_core::store::KeySlot;
use rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

pub const RP_ID: &str = "pim";

pub struct Enrolled {
    pub credential_id: Vec<u8>,
    pub salt: [u8; 32],
    pub secret: Zeroizing<Vec<u8>>,
}

fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    b
}

/// Debug builds only: `PIM_FAKE_FIDO=1` simulates one key with PIN 123456,
/// so the UI self-test can run the whole flow without hardware. Release
/// builds don't contain this.
#[cfg(debug_assertions)]
mod fake {
    use super::*;
    pub const PIN: &str = "123456";
    pub fn on() -> bool {
        std::env::var("PIM_FAKE_FIDO").as_deref() == Ok("1")
    }
    fn secret(cred: &[u8], salt: &[u8]) -> Zeroizing<Vec<u8>> {
        let k = pim_core::crypto::Key::from_bytes([0x5a; 32]);
        let mut purpose = pim_core::hex::encode(cred);
        purpose.push_str(&pim_core::hex::encode(salt));
        Zeroizing::new(k.subkey(&purpose).as_bytes().to_vec())
    }
    fn pin_ok(pin: &str) -> Result<(), String> {
        std::thread::sleep(std::time::Duration::from_millis(300)); // "touch"
        if pin == PIN { Ok(()) } else { Err("Wrong security-key PIN.".into()) }
    }
    pub fn enroll(pin: &str) -> Result<Enrolled, String> {
        pin_ok(pin)?;
        let mut credential_id = b"fake-credential-".to_vec();
        credential_id.extend_from_slice(&random32()[..8]);
        let salt = random32();
        let secret = secret(&credential_id, &salt);
        Ok(Enrolled { credential_id, salt, secret })
    }
    pub fn unlock(slots: &[KeySlot], pin: &str) -> Result<(uuid::Uuid, Zeroizing<Vec<u8>>), String> {
        pin_ok(pin)?;
        let slot = slots
            .iter()
            .find(|s| s.credential_id.starts_with(b"fake-credential-"))
            .ok_or("This security key isn't set up for this vault. Use your password, or another key.")?;
        Ok((slot.id, secret(&slot.credential_id, &slot.salt)))
    }
}

/// True only in a debug build with PIM_FAKE_FIDO=1 (simulated key).
pub fn simulated() -> bool {
    #[cfg(debug_assertions)]
    return fake::on();
    #[cfg(not(debug_assertions))]
    false
}

/// Paths of connected FIDO2 keys.
pub fn devices() -> Vec<String> {
    #[cfg(debug_assertions)]
    if fake::on() {
        return vec!["fake".into()];
    }
    let Ok(list) = DeviceList::list_devices(16) else { return Vec::new() };
    list.filter_map(|info| info.path.to_str().ok().map(str::to_string)).collect()
}

fn open_one() -> Result<Device, String> {
    let paths = devices();
    match paths.len() {
        0 => Err("No security key found. Plug in your YubiKey and try again.".into()),
        1 => {
            let dev = Device::open(&paths[0]).map_err(|e| format!("Couldn't open the security key: {e}"))?;
            check_capable(&dev)?;
            Ok(dev)
        }
        _ => Err("More than one security key is plugged in. Leave only the one you want to add.".into()),
    }
}

fn check_capable(dev: &Device) -> Result<(), String> {
    if !dev.is_fido2() {
        return Err("This security key doesn't support FIDO2.".into());
    }
    let info = dev.info().map_err(friendly)?;
    if !info.extensions().contains(&"hmac-secret") {
        return Err("This security key doesn't support hmac-secret, which unlocking needs.".into());
    }
    if !dev.has_pin() {
        return Err("Set a FIDO2 PIN on this key first (for example with Yubico Authenticator, or `ykman fido access change-pin`).".into());
    }
    Ok(())
}

/// Creates a credential and gets its secret. The user touches the key twice.
pub fn enroll(pin: &str) -> Result<Enrolled, String> {
    #[cfg(debug_assertions)]
    if fake::on() {
        return fake::enroll(pin);
    }
    let dev = open_one()?;
    let mut cred = Credential::new().map_err(friendly)?;
    cred.set_client_data_hash(random32()).map_err(friendly)?;
    cred.set_rp(RP_ID, "pim").map_err(friendly)?;
    cred.set_user(random32(), "pim vault", Some("pim vault"), None).map_err(friendly)?;
    cred.set_cose_type(CoseType::ES256).map_err(friendly)?;
    cred.set_extension(Extensions::HMAC_SECRET).map_err(friendly)?;
    cred.set_rk(Opt::False).map_err(friendly)?;
    dev.make_credential(&mut cred, Some(pin)).map_err(friendly)?;
    let credential_id = cred.id().to_vec();
    let salt = random32();
    let secret = assert_secret(&dev, &credential_id, &salt, pin)?;
    Ok(Enrolled { credential_id, salt, secret })
}

fn assert_secret(dev: &Device, credential_id: &[u8], salt: &[u8], pin: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut req = AssertRequest::new().map_err(friendly)?;
    req.set_client_data_hash(random32()).map_err(friendly)?;
    req.set_rp(RP_ID).map_err(friendly)?;
    req.set_allow_credential(credential_id).map_err(friendly)?;
    req.set_extensions(Extensions::HMAC_SECRET).map_err(friendly)?;
    req.set_hmac_salt(salt).map_err(friendly)?;
    req.set_up(Opt::True).map_err(friendly)?;
    let out = dev.get_assertion(req, Some(pin)).map_err(friendly)?;
    let a = out.iter().next().ok_or("The security key gave no answer.")?;
    let secret = Zeroizing::new(a.hmac_secret().to_vec());
    if secret.len() != 32 {
        return Err("The security key didn't return an hmac-secret.".into());
    }
    Ok(secret)
}

/// Whether `dev` holds `credential_id`: a silent check (no PIN, no touch).
fn holds(dev: &Device, credential_id: &[u8]) -> bool {
    let Ok(mut req) = AssertRequest::new() else { return false };
    let ok = req.set_client_data_hash(random32()).is_ok()
        && req.set_rp(RP_ID).is_ok()
        && req.set_allow_credential(credential_id).is_ok()
        && req.set_up(Opt::False).is_ok();
    ok && dev.get_assertion(req, None).is_ok()
}

/// Finds which enrolled key is plugged in and gets its secret (PIN + touch).
pub fn unlock_secret(slots: &[KeySlot], pin: &str) -> Result<(uuid::Uuid, Zeroizing<Vec<u8>>), String> {
    #[cfg(debug_assertions)]
    if fake::on() {
        return fake::unlock(slots, pin);
    }
    let paths = devices();
    if paths.is_empty() {
        return Err("No security key found. Plug in your YubiKey and try again.".into());
    }
    for path in &paths {
        let Ok(dev) = Device::open(path) else { continue };
        if let Some(slot) = slots.iter().find(|s| s.rp_id == RP_ID && holds(&dev, &s.credential_id)) {
            let secret = assert_secret(&dev, &slot.credential_id, &slot.salt, pin)?;
            return Ok((slot.id, secret));
        }
    }
    Err("This security key isn't set up for this vault. Use your password, or another key.".into())
}

/// Plain-language messages for the errors people actually hit.
fn friendly(e: fido2_rs::error::Error) -> String {
    let raw = e.to_string();
    let lower = raw.to_lowercase();
    if lower.contains("pin_invalid") {
        "Wrong security-key PIN.".into()
    } else if lower.contains("pin_auth_blocked") {
        "Too many wrong PINs. Unplug the key, plug it back in, and try again.".into()
    } else if lower.contains("pin_blocked") {
        "This key's PIN is blocked after too many wrong tries. It has to be reset, which erases its FIDO2 credentials.".into()
    } else if lower.contains("action_timeout") || lower.contains("user_action_timeout") || lower.contains("timeout") {
        "The key wasn't touched in time. Try again and touch it when it blinks.".into()
    } else if lower.contains("pin_policy") || lower.contains("pin_not_set") {
        "Set a FIDO2 PIN on this key first.".into()
    } else if lower.contains("operation_denied") || lower.contains("keepalive_cancel") {
        "Cancelled.".into()
    } else {
        format!("Security key error: {raw}")
    }
}
