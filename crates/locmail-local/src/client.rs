//! A small client for a running engine, used by the CLI and the desktop shell.
//!
//! The control key is only ever sent after the engine has proved that it knows
//! the same key, so an unrelated process squatting on the port learns nothing.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    CLIENT_HEADER, ControlKey, DataDir, RuntimeInfo, control_key::ControlKeyError, lock, random,
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("no LOC MAIL engine is running")]
    NotRunning,
    #[error("the process listening at {0} failed the engine identity check")]
    Untrusted(SocketAddr),
    #[error("cannot read engine state: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    ControlKey(#[from] ControlKeyError),
    #[error(transparent)]
    Random(#[from] random::RandomError),
    #[error("request to the engine failed: {0}")]
    Http(#[from] reqwest::Error),
}

#[derive(Serialize)]
struct ChallengeRequest<'a> {
    nonce: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChallengeResponse {
    proof: String,
    instance_id: Uuid,
}

/// What a native client needs to follow the engine's event stream.
pub struct EventsEndpoint {
    pub url: String,
    /// Value of the `Authorization` header, which entitles the connection to
    /// take over notifications.
    pub authorization: String,
}

/// A verified connection to a running engine.
#[derive(Clone)]
pub struct EngineClient {
    http: reqwest::Client,
    key: ControlKey,
    info: RuntimeInfo,
}

impl EngineClient {
    /// Locates the engine that owns `data_dir` and verifies its identity.
    pub async fn discover(data_dir: &DataDir) -> Result<Self, ClientError> {
        if !lock::is_locked(&data_dir.lock_path())? {
            return Err(ClientError::NotRunning);
        }
        let info = RuntimeInfo::read(&data_dir.runtime_path())?.ok_or(ClientError::NotRunning)?;
        let key = ControlKey::load(&data_dir.control_key_path())?;
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static(CLIENT_HEADER),
            HeaderValue::from_static("native"),
        );
        let http = reqwest::Client::builder()
            // The engine is always local: a system proxy must never see these
            // requests, and the engine never redirects.
            .no_proxy()
            .redirect(Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .default_headers(headers)
            .build()?;
        let client = Self { http, key, info };
        client.verify_identity().await?;
        Ok(client)
    }

    pub fn info(&self) -> &RuntimeInfo {
        &self.info
    }

    /// Base URL for connecting to the engine from this machine.
    pub fn base_url(&self) -> String {
        format!("http://{}", connectable(self.info.http_addr))
    }

    /// The dashboard URL as presented to people.
    pub fn dashboard_url(&self) -> String {
        let address = connectable(self.info.http_addr);
        if address.ip().is_loopback() {
            format!("http://localhost:{}", address.port())
        } else {
            format!("http://{address}")
        }
    }

    pub fn events_endpoint(&self) -> EventsEndpoint {
        EventsEndpoint {
            url: format!("ws://{}/api/v1/events", connectable(self.info.http_addr)),
            authorization: format!("Bearer {}", self.key.reveal()),
        }
    }

    pub async fn shutdown(&self) -> Result<(), ClientError> {
        self.http
            .post(format!("{}/api/v1/system/shutdown", self.base_url()))
            .bearer_auth(self.key.reveal())
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    async fn verify_identity(&self) -> Result<(), ClientError> {
        let nonce = random::token()?;
        let response = self
            .http
            .post(format!("{}/api/v1/system/challenge", self.base_url()))
            .json(&ChallengeRequest { nonce: &nonce })
            .send()
            .await?;
        let untrusted = || ClientError::Untrusted(self.info.http_addr);
        if !response.status().is_success() {
            return Err(untrusted());
        }
        let response: ChallengeResponse = response.json().await.map_err(|_| untrusted())?;
        if response.instance_id == self.info.instance_id
            && self.key.verify_identity_proof(&nonce, &response.proof)
        {
            Ok(())
        } else {
            Err(untrusted())
        }
    }
}

/// Wildcard bind addresses are not connectable; use loopback instead.
fn connectable(address: SocketAddr) -> SocketAddr {
    match address.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(Ipv4Addr::LOCALHOST.into(), address.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(Ipv6Addr::LOCALHOST.into(), address.port())
        }
        _ => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_addresses_become_loopback() {
        let v4 = connectable("0.0.0.0:80".parse().unwrap());
        assert_eq!(v4.to_string(), "127.0.0.1:80");
        let v6 = connectable("[::]:80".parse().unwrap());
        assert_eq!(v6.to_string(), "[::1]:80");
        let concrete: SocketAddr = "127.0.0.1:81".parse().unwrap();
        assert_eq!(connectable(concrete), concrete);
    }

    #[tokio::test]
    async fn reports_not_running_without_an_engine() {
        let dir = tempfile::tempdir().unwrap();
        let result = EngineClient::discover(&DataDir::at(dir.path())).await;
        assert!(matches!(result, Err(ClientError::NotRunning)));
    }
}
