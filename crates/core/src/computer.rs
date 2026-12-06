use std::path::Path;

use iroh::{Endpoint, EndpointId, endpoint::presets};

use crate::{Result, secret_key, shared::constants::ALPN};

#[derive(Debug, Clone)]
pub struct Computer {
    endpoint: Endpoint,
}

impl Computer {
    pub async fn bind(endpoint_key_file: Option<&Path>) -> Result<Self> {
        let secret_key = match endpoint_key_file {
            Some(path) => secret_key::load_or_create(path)?,
            None => secret_key::load_or_create(&secret_key::default_path()?)?,
        };
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(secret_key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await?;
        Ok(Self { endpoint })
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn fmt_short_id(&self) -> String {
        self.endpoint.id().fmt_short().to_string()
    }

    pub async fn online(&self) {
        self.endpoint.online().await;
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }

    pub(crate) fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }
}
