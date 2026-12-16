use crate::{Failure, Reply, Request, VERSION, host::Host, security};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeServer},
    sync::Semaphore,
    time::{sleep, timeout},
};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED,
};

const REQUEST_LIMIT: usize = 128 * 1024;
const REPLY_LIMIT: usize = 2 * 1024 * 1024;
const IO_WAIT: Duration = Duration::from_secs(4);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame<T> {
    version: u16,
    body: T,
}

async fn receive<T: DeserializeOwned>(
    io: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> Result<Frame<T>> {
    let len = io.read_u32().await? as usize;
    ensure!((1..=max).contains(&len), "invalid host frame length");
    let mut bytes = vec![0; len];
    io.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn send<T: Serialize>(
    io: &mut (impl AsyncWrite + Unpin),
    body: &T,
    max: usize,
) -> Result<()> {
    let bytes = serde_json::to_vec(&Frame {
        version: VERSION,
        body,
    })?;
    ensure!(bytes.len() <= max, "oversized host frame");
    io.write_u32(bytes.len() as u32).await?;
    io.write_all(&bytes).await?;
    Ok(())
}

#[derive(Clone)]
pub struct Endpoint {
    sid: String,
    name: String,
}
impl Endpoint {
    pub fn current() -> Result<Self> {
        let sid = security::current_sid()?;
        let name = format!(r"\\.\pipe\agent-control.sessions.v1.{sid}");
        Ok(Self { sid, name })
    }

    /// Separate current-user namespace for disposable process tests only.
    #[doc(hidden)]
    pub fn isolated(test_id: Uuid) -> Result<Self> {
        let mut ep = Self::current()?;
        ep.name.push_str(&format!(".test.{test_id}"));
        Ok(ep)
    }

    /// Retry a busy connection only before writing. A broken connection after
    /// submission cannot tell us if an operation took effect.
    pub async fn request(&self, request: Request) -> Result<Reply> {
        let mut pipe = timeout(IO_WAIT, async {
            loop {
                match ClientOptions::new().open(&self.name) {
                    Ok(client) => break Ok(client),
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                        sleep(Duration::from_millis(15)).await
                    }
                    Err(e) => break Err(e),
                }
            }
        })
        .await
        .context("local host busy")?
        .context("host unavailable")?;
        security::verify_owner(&pipe, &self.sid)?;
        timeout(Duration::from_secs(15), async {
            send(&mut pipe, &request, REQUEST_LIMIT).await?;
            let response = receive::<Reply>(&mut pipe, REPLY_LIMIT).await?;
            ensure!(response.version == VERSION, "incompatible host reply");
            let _ = pipe.write_u8(1).await;
            Ok::<_, anyhow::Error>(response.body)
        })
        .await
        .context("host timeout, outcome unknown")?
        .context("host call interrupted, outcome unknown")
    }

    pub async fn serve(&self) -> Result<()> {
        let host = Arc::new(Host::new());
        let slots = Arc::new(Semaphore::new(32));
        let mut listener = security::listen(&self.name, &self.sid, true)
            .context("cannot own local host endpoint")?;
        loop {
            let permit = tokio::select! {
                _=host.quit.notified()=>return Ok(()),
                p=slots.clone().acquire_owned()=>p?,
            };
            let accepted = tokio::select! {
                _=host.quit.notified()=>return Ok(()),
                result=listener.connect()=>result,
            };
            // Keep a server instance alive continuously. No other host can
            // claim the name between accepting and waiting for the next client.
            let next = security::listen(&self.name, &self.sid, false)?;
            let connected = std::mem::replace(&mut listener, next);
            if let Err(error) = accepted {
                // A client is allowed to disappear before ConnectNamedPipe
                // completes. Retire just this instance, never its workers.
                if matches!(
                    error.raw_os_error().map(|v| v as u32),
                    Some(ERROR_NO_DATA | ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED)
                ) {
                    continue;
                }
                return Err(error.into());
            }
            let host = host.clone();
            tokio::spawn(async move {
                let _permit = permit;
                exchange(connected, host).await;
            });
        }
    }
}

async fn exchange(mut pipe: NamedPipeServer, host: Arc<Host>) {
    let reply = match timeout(IO_WAIT, receive::<Request>(&mut pipe, REQUEST_LIMIT)).await {
        Ok(Ok(frame)) if frame.version == VERSION => host.handle(frame.body).await,
        Ok(Ok(_)) => Failure::IncompatibleVersion.into(),
        _ => Failure::BadRequest.into(),
    };
    let _ = timeout(IO_WAIT, async {
        send(&mut pipe, &reply, REPLY_LIMIT).await?;
        // Wait for consumption so closing a server handle cannot discard a reply.
        let _ = pipe.read_u8().await;
        Ok::<_, anyhow::Error>(())
    })
    .await;
    if reply == Reply::ShuttingDown {
        host.quit.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn malformed_frames_fail_closed() {
        assert!(
            receive::<Request>(&mut &[0xffu8; 4][..], REQUEST_LIMIT)
                .await
                .is_err()
        );
        assert!(
            receive::<Request>(&mut &[0, 0, 0, 1, 0][..], REQUEST_LIMIT)
                .await
                .is_err()
        );
        assert!(serde_json::from_str::<Request>(r#"{"request":"list","action":"stop"}"#).is_err());
        assert!(
            serde_json::from_str::<crate::Change>(r#"{"action":"shutdown","session":"extra"}"#)
                .is_err()
        );
    }

    #[tokio::test]
    async fn early_disconnect_owner_check_and_wrong_version_leave_host_alive() {
        let ep = Endpoint::isolated(Uuid::new_v4()).unwrap();
        let server = ep.clone();
        let task = tokio::spawn(async move { server.serve().await });
        let deadline = tokio::time::Instant::now() + IO_WAIT;
        async fn connect(
            ep: &Endpoint,
            deadline: tokio::time::Instant,
        ) -> tokio::net::windows::named_pipe::NamedPipeClient {
            loop {
                if let Ok(client) = ClientOptions::new().open(&ep.name) {
                    return client;
                }
                assert!(tokio::time::Instant::now() < deadline);
                sleep(Duration::from_millis(10)).await;
            }
        }
        let first = connect(&ep, deadline).await;
        assert!(security::verify_owner(&first, "S-1-0-0").is_err());
        drop(first);
        let mut pipe = connect(&ep, deadline).await;
        let bytes = serde_json::to_vec(&Frame {
            version: VERSION + 1,
            body: Request::List {},
        })
        .unwrap();
        pipe.write_u32(bytes.len() as u32).await.unwrap();
        pipe.write_all(&bytes).await.unwrap();
        let response = timeout(IO_WAIT, receive::<Reply>(&mut pipe, REPLY_LIMIT))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(response.body, Failure::IncompatibleVersion.into());
        drop(pipe);
        let Reply::Running { host, .. } = ep.request(Request::List {}).await.unwrap() else {
            panic!()
        };
        assert_eq!(
            ep.request(Request::Apply {
                host,
                operation: Uuid::new_v4(),
                change: crate::Change::Shutdown {}
            })
            .await
            .unwrap(),
            Reply::ShuttingDown
        );
        timeout(IO_WAIT, task).await.unwrap().unwrap().unwrap();
    }
}
