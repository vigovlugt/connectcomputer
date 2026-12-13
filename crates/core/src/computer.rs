use std::path::Path;

use iroh::{Endpoint, EndpointId, endpoint::presets};

use crate::{
    Result, secret_key,
    shared::{constants::ALPN, utils::sanitize_name},
};

#[derive(Debug, Clone)]
pub struct Computer {
    endpoint: Endpoint,
    name: String,
}

impl Computer {
    pub async fn bind(endpoint_key_file: Option<&Path>) -> Result<Self> {
        let secret_key = secret_key::load(endpoint_key_file)?;
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(secret_key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await?;
        let name = sanitize_name(&gethostname::gethostname().to_string_lossy(), endpoint.id());
        Ok(Self { endpoint, name })
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn name(&self) -> &str {
        &self.name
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
