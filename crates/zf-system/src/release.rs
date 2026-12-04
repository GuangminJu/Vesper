use std::path::Path;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use zf_core::{Error, Result};

#[derive(Debug, Clone)]
pub struct ReleaseSigner {
    signing_key: SigningKey,
}

impl ReleaseSigner {
    pub fn from_seed(seed: &[u8]) -> Result<Self> {
        if seed.len() < 16 {
            return Err(Error::Config(
                "release seed must be at least 16 bytes".into(),
            ));
        }
        let digest = Sha256::digest(seed);
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&digest);
        Ok(Self {
            signing_key: SigningKey::from_bytes(&bytes),
        })
    }

    pub fn verifying_key_hex(&self) -> String {
        hex::encode(self.signing_key.verifying_key().to_bytes())
    }

    pub fn sign_file(&self, path: &Path) -> Result<String> {
        let bytes = std::fs::read(path)?;
        let signature: Signature = self.signing_key.sign(&bytes);
        Ok(hex::encode(signature.to_bytes()))
    }

    pub fn verify_file(path: &Path, public_key_hex: &str, signature_hex: &str) -> Result<()> {
        let key_bytes =
            hex::decode(public_key_hex).map_err(|error| Error::Config(error.to_string()))?;
        let key_bytes: [u8; 32] = key_bytes
            .try_into()
            .map_err(|_| Error::Config("invalid public key".into()))?;
        let key = VerifyingKey::from_bytes(&key_bytes)
            .map_err(|error| Error::Config(error.to_string()))?;
        let signature_bytes =
            hex::decode(signature_hex).map_err(|error| Error::Config(error.to_string()))?;
        let signature_bytes: [u8; 64] = signature_bytes
            .try_into()
            .map_err(|_| Error::Config("invalid signature".into()))?;
        let signature = Signature::from_bytes(&signature_bytes);
        key.verify(&std::fs::read(path)?, &signature)
            .map_err(|error| Error::Tool(format!("signature verification failed: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_can_be_signed_and_verified() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("release.bin");
        std::fs::write(&path, b"release").unwrap();
        let signer = ReleaseSigner::from_seed(b"test-seed-1234567890").unwrap();
        let signature = signer.sign_file(&path).unwrap();
        ReleaseSigner::verify_file(&path, &signer.verifying_key_hex(), &signature).unwrap();
        std::fs::write(&path, b"tampered").unwrap();
        assert!(
            ReleaseSigner::verify_file(&path, &signer.verifying_key_hex(), &signature).is_err()
        );
    }
}
