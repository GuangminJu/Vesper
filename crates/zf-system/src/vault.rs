use keyring::Entry;
use zf_core::{Error, Result};

#[derive(Debug, Clone)]
pub struct Vault {
    service: String,
}

impl Vault {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
        }
    }

    pub fn set(&self, name: &str, secret: &str) -> Result<()> {
        Entry::new(&self.service, name)
            .map_err(|error| Error::Config(error.to_string()))?
            .set_password(secret)
            .map_err(|error| Error::Config(error.to_string()))
    }

    pub fn get(&self, name: &str) -> Result<Option<String>> {
        match Entry::new(&self.service, name) {
            Ok(entry) => match entry.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(Error::Config(error.to_string())),
            },
            Err(error) => Err(Error::Config(error.to_string())),
        }
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        Entry::new(&self.service, name)
            .map_err(|error| Error::Config(error.to_string()))?
            .delete_credential()
            .map_err(|error| Error::Config(error.to_string()))
    }
}
