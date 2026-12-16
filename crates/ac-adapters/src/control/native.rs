//! Read-only native connections. Each submission gets its own transport.
use super::{Profile, SessionKey};
use crate::acp::executable;
use ac_core::Transport;
use anyhow::{Context, Result, bail, ensure};
use hc_core::{CodexClient, HermesClient, Receipt, ReceiptStatus};
use std::time::Duration;
use tokio::time::timeout;

pub use hc_core::{Family, SessionRow, TranscriptRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    Hermes,
    Codex,
}

impl Native {
    pub fn profile(self) -> &'static str {
        match self {
            Self::Hermes => "hermes",
            Self::Codex => "codex",
        }
    }

    pub fn transport(self) -> Transport {
        match self {
            Self::Hermes => Transport::Gateway,
            Self::Codex => Transport::AppServer,
        }
    }

    fn family(self) -> Family {
        match self {
            Self::Hermes => Family::Hermes,
            Self::Codex => Family::Codex,
        }
    }

    pub(super) fn for_profile(profile: Profile) -> Option<Self> {
        [Self::Hermes, Self::Codex]
            .into_iter()
            .find(|n| n.profile() == profile.id() && profile.0.launch(n.transport()).is_some())
    }

    pub(super) fn resolve(self) -> Result<String> {
        let profile = Profile::resolve(self.profile())?;
        let spec = profile
            .0
            .launch(self.transport())
            .context("missing native transport")?;
        let expected: &[&str] = match self {
            Self::Hermes => &["gateway", "attach", "--json"],
            Self::Codex => &["app-server"],
        };
        // Native clients own the protocol-specific argument list and receipt handling.
        ensure!(
            spec.args == expected && spec.env.is_empty(),
            "unsupported native launch parameters"
        );
        executable(&spec.command)?
            .into_os_string()
            .into_string()
            .map_err(|_| anyhow::anyhow!("non-Unicode native executable path"))
    }

    pub(super) async fn connect(self) -> Result<Reader> {
        self.connect_with(&self.resolve()?).await
    }

    async fn connect_with(self, bin: &str) -> Result<Reader> {
        let client = match self {
            Self::Hermes => {
                let info = hc_core::attach_with(bin).await?;
                let client = timeout(Duration::from_secs(20), HermesClient::connect(&info))
                    .await
                    .context("gateway connection timed out")?
                    .map_err(|_| anyhow::anyhow!("gateway connect failed"))?;
                Client::Hermes(Box::new(client))
            }
            Self::Codex => {
                let mut client = CodexClient::spawn_with(bin, &["app-server"]).await?;
                timeout(Duration::from_secs(25), client.initialize())
                    .await
                    .context("app-server initialization timed out")??;
                Client::Codex(Box::new(client))
            }
        };
        Ok(Reader {
            native: self,
            client,
        })
    }

    pub(super) async fn send(self, bin: &str, id: &str, text: &str) -> Result<Receipt> {
        let receipt = match self {
            Self::Hermes => timeout(
                Duration::from_secs(125),
                hc_core::send_message_with_bin(bin, id, text),
            )
            .await
            .context("Hermes admission unknown. Check the session before retrying")??,
            Self::Codex => hc_core::queue_message_cli(bin, id, text).await?,
        };
        self.check_receipt(id, receipt)
    }

    fn check_receipt(self, id: &str, receipt: Receipt) -> Result<Receipt> {
        ensure!(
            receipt.family == self.family() && receipt.target_id == id,
            "native receipt target mismatch"
        );
        ensure!(
            receipt.status == ReceiptStatus::Queued && !receipt.submission_id.trim().is_empty(),
            "native admission unconfirmed"
        );
        Ok(receipt)
    }
}

enum Client {
    Hermes(Box<HermesClient>),
    Codex(Box<CodexClient>),
}

/// A native read handle can never send, resume or acquire ownership.
pub struct Reader {
    native: Native,
    client: Client,
}

pub struct Transcript {
    pub rows: Vec<TranscriptRow>,
    pub latest_assistant: Option<String>,
}

impl Reader {
    pub async fn list(&mut self) -> Result<Vec<SessionRow>> {
        let rows = match &mut self.client {
            Client::Hermes(client) => client.list_sessions().await?,
            Client::Codex(client) => client.thread_list(30).await?,
        };
        ensure!(
            rows.iter().all(|row| row.family == self.native.family()),
            "native roster mismatch"
        );
        Ok(rows)
    }

    pub async fn transcript(&mut self, key: &SessionKey, limit: u32) -> Result<Transcript> {
        if key.profile != self.native.profile() || key.transport != self.native.transport() {
            bail!("transcript target belongs to a different connection");
        }
        match &mut self.client {
            Client::Hermes(client) => {
                let rows = client.transcript(&key.id, limit).await?;
                let latest_assistant = rows
                    .iter()
                    .filter(|r| r.role == "assistant")
                    .max_by_key(|r| r.at_ms)
                    .map(|r| r.text.clone());
                Ok(Transcript {
                    rows,
                    latest_assistant,
                })
            }
            Client::Codex(client) => {
                let transcript = client.thread_transcript(&key.id, limit).await?;
                Ok(Transcript {
                    rows: transcript.rows,
                    latest_assistant: transcript.latest_assistant,
                })
            }
        }
    }

    pub async fn close(self) {
        let _ = timeout(Duration::from_secs(3), async move {
            match self.client {
                Client::Hermes(client) => {
                    let _ = client.close().await;
                }
                Client::Codex(client) => client.shutdown().await,
            }
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_is_bound_to_family_id_and_result() {
        let check = |family, id: &str, status| {
            Native::Hermes.check_receipt(
                "chosen",
                Receipt {
                    family,
                    target_id: id.into(),
                    submission_id: "request".into(),
                    status,
                    error: None,
                },
            )
        };
        assert!(check(Family::Hermes, "chosen", ReceiptStatus::Queued).is_ok());
        assert!(check(Family::Codex, "chosen", ReceiptStatus::Queued).is_err());
        assert!(check(Family::Hermes, "other", ReceiptStatus::Queued).is_err());
        assert!(check(Family::Hermes, "chosen", ReceiptStatus::Failed).is_err());
    }
}
