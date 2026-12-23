//! Ed25519 PKCS#8 PEM signing and SPKI DER verification, compatible with WebCrypto.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
const PUBLIC: &[u8] = &[48, 42, 48, 5, 6, 3, 43, 101, 112, 3, 33, 0];
const PRIVATE: &[u8] = &[48, 46, 2, 1, 0, 48, 5, 6, 3, 43, 101, 112, 4, 34, 4, 32];
pub fn public(key: &Ed25519KeyPair) -> Vec<u8> {
    [PUBLIC, key.public_key().as_ref()].concat()
}
pub fn key(path: &Path) -> R<Ed25519KeyPair> {
    let path = path.canonicalize()?;
    ensure(
        !inside(&env::current_dir()?.canonicalize()?, &path),
        "Signing key must be outside project",
    )?;
    let pem = fs::read_to_string(path)?;
    let b = pem
        .trim()
        .strip_prefix("-----BEGIN PRIVATE KEY-----")
        .and_then(|s| s.strip_suffix("-----END PRIVATE KEY-----"))
        .ok_or("Expected Ed25519 signing key")?;
    let der = STANDARD.decode(b.split_whitespace().collect::<String>())?;
    Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
        .map_err(|_| "Expected Ed25519 signing key".into())
}
pub fn sign(doc: &V, key: &Ed25519KeyPair) -> R<V> {
    let payload = serde_json::to_string(doc)?;
    let signature = encode(key.sign(payload.as_bytes()).as_ref());
    Ok(json!({"schema":1,"payload":payload,"signature":signature}))
}
pub fn verify(envelope: &V, key: &[u8]) -> R<V> {
    ensure(
        envelope["schema"] == 1 && key.len() == 44 && key.starts_with(PUBLIC),
        "Invalid signed release",
    )?;
    let payload = field(envelope, "payload")?;
    let sig = decode(field(envelope, "signature")?, 64)?;
    UnparsedPublicKey::new(&ED25519, &key[PUBLIC.len()..])
        .verify(payload.as_bytes(), &sig)
        .map_err(|_| "Invalid release signature")?;
    Ok(serde_json::from_str(payload)?)
}
pub fn generate(dir: &Path) -> R<()> {
    let root = env::current_dir()?.canonicalize()?;
    let path = std::path::absolute(dir)?;
    safe(&path)?;
    ensure(
        !inside(&root, &existing_parent(&path)?),
        "Key directory must be outside project",
    )?;
    fs::create_dir_all(&path)?;
    let dest = path.canonicalize()?;
    ensure(
        !inside(&root, &dest),
        "Key directory must be outside project",
    )?;
    let mut seed = [0; 32];
    SystemRandom::new()
        .fill(&mut seed)
        .map_err(|_| "OS random unavailable")?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| "Key generation failed")?;
    let pk = public(&pair);
    let body = STANDARD.encode([PRIVATE, &seed].concat());
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut private = opts
        .open(dest.join("release-private.pem"))
        .map_err(|e| format!("Cannot create signing key (EEXIST if already present): {e}"))?;
    writeln!(
        private,
        "-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----"
    )?;
    private.sync_all()?;
    fs::File::create_new(dest.join("release-public.der"))?.write_all(&pk)?;
    println!(
        "export const releaseTrustKey = Uint8Array.from({});",
        json!(pk)
    );
    Ok(())
}
#[test]
fn reject_tampered_payload() {
    let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let doc = json!({"sequence":1});
    let mut envelope = sign(&doc, &pair).unwrap();
    assert_eq!(verify(&envelope, &public(&pair)).unwrap(), doc);
    envelope["payload"] = json!("{}");
    assert!(verify(&envelope, &public(&pair)).is_err())
}
