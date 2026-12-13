// Deployment must pin the SPKI DER public key here, independently of release.json.
// null preserves the development launcher; production must configure a key.
export const releaseTrustKey = null;
