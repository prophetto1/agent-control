use crate::conversation::Chat;
use crate::{Change, Failure, Reply, Request, Terminal};
use ac_adapters::control::{Input, Profile, Session, Target};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, oneshot};
use uuid::Uuid;

const MAX_WORKERS: usize = 128;
const MAX_OPERATIONS: usize = 65536;
const CONTROL_TTL: Duration = Duration::from_secs(15);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_writer_cannot_renew_or_release_its_successor() {
        let stale = Uuid::new_v4();
        let mut writer = Writer(Some((stale, Instant::now() - CONTROL_TTL)));
        assert_eq!(writer.validate(Some(stale)), Err(Failure::ControlLost));
        let Reply::Granted { lease } = writer.change(None) else {
            panic!()
        };
        assert_eq!(writer.change(Some(stale)), Failure::ControlLost.into());
        assert_eq!(writer.validate(Some(lease)), Ok(()));
    }

    #[tokio::test]
    async fn launch_reservation_blocks_shutdown_and_a_refusal_cannot_replay_as_success() {
        let host = Arc::new(Host::new());
        let op = Uuid::new_v4();
        let launch = Change::Launch {
            profile: "grok".into(),
            cwd: std::env::current_dir().unwrap(),
        };
        assert!(host.admit(op, &launch).is_ok());
        assert_eq!(host.admit(op, &launch), Err(Reply::Pending));
        let stop = Uuid::new_v4();
        assert_eq!(
            host.apply(stop, Change::Shutdown {}).await,
            Failure::ActiveSessions.into()
        );
        assert_eq!(
            host.install(Err(Failure::LaunchFailed)),
            Failure::LaunchFailed.into()
        );
        assert_eq!(
            host.apply(stop, Change::Shutdown {}).await,
            Failure::ActiveSessions.into()
        );
        assert_eq!(
            host.apply(Uuid::new_v4(), Change::Shutdown {}).await,
            Reply::ShuttingDown
        );
        assert_eq!(
            host.apply(Uuid::new_v4(), launch).await,
            Failure::ShuttingDown.into()
        );
    }
}

enum Command {
    Snapshot,
    Screen,
    Output(u64, Option<(u16, u16)>),
    Keys(String),
    Resize(u16, u16),
    Stop,
}
struct Job {
    command: Command,
    response: oneshot::Sender<Reply>,
}
struct Worker {
    terminal: Terminal,
    tx: mpsc::Sender<Job>,
    stopping: bool,
    writer: Writer,
}

// One writer per live generation, like CCCC's terminal attachment registry.
// A disconnected desktop must never block a new controller indefinitely.
#[derive(Default)]
struct Writer(Option<(Uuid, Instant)>);

impl Writer {
    fn validate(&mut self, lease: Option<Uuid>) -> Result<(), Failure> {
        self.0 = self.0.filter(|(_, last)| last.elapsed() < CONTROL_TTL);
        match (self.0, lease) {
            (None, None) => Ok(()), // CLI when no desktop controls the worker
            (Some((id, _)), Some(token)) if token == id => {
                self.0 = Some((id, Instant::now()));
                Ok(())
            }
            (_, Some(_)) => Err(Failure::ControlLost),
            _ => Err(Failure::ControlBusy),
        }
    }

    fn change(&mut self, release: Option<Uuid>) -> Reply {
        if let Err(reason) = self.validate(release) {
            return reason.into();
        }
        if release.is_some() {
            self.0 = None;
            Reply::Released
        } else {
            let lease = Uuid::new_v4();
            self.0 = Some((lease, Instant::now()));
            Reply::Granted { lease }
        }
    }
}
struct Operation {
    fingerprint: [u8; 32],
    result: Option<Reply>,
}

#[derive(Default)]
struct Registry {
    workers: HashMap<Uuid, Worker>,
    chats: HashMap<Uuid, Chat>,
    operations: HashMap<Uuid, Operation>,
    launching: usize,
    shutting_down: bool,
}

impl Registry {
    fn count(&self) -> usize {
        self.workers.len() + self.chats.len() + self.launching
    }
}

pub(super) struct Host {
    instance: Uuid,
    // Admission and lookup only. The session tasks own all runtime handles.
    registry: Mutex<Registry>,
    pub quit: Notify,
}

impl Host {
    pub fn new() -> Self {
        Self {
            instance: Uuid::new_v4(),
            registry: Mutex::default(),
            quit: Notify::new(),
        }
    }

    pub async fn handle(self: &Arc<Self>, request: Request) -> Reply {
        match request {
            Request::List {} => {
                let registry = self.registry.lock().unwrap();
                let mut terminals: Vec<_> = registry
                    .workers
                    .values()
                    .map(|w| w.terminal.clone())
                    .collect();
                terminals.sort_by_key(|t| t.session);
                Reply::Running {
                    host: self.instance,
                    terminals,
                }
            }
            Request::Screen { host, .. }
            | Request::Conversations { host }
            | Request::Transcript { host, .. }
            | Request::Permissions { host }
            | Request::Tools { host, .. }
            | Request::Permission { host, .. }
            | Request::Catalog { host }
            | Request::Watch { host, .. }
            | Request::Output { host, .. }
            | Request::Apply { host, .. }
                if host != self.instance =>
            {
                Failure::StaleHost.into()
            }
            Request::Conversations { .. } => {
                let mut conversations: Vec<_> = self
                    .registry
                    .lock()
                    .unwrap()
                    .chats
                    .values()
                    .map(Chat::info)
                    .collect();
                conversations.sort_by_key(|c| c.session);
                Reply::Conversations {
                    host: self.instance,
                    conversations,
                }
            }
            Request::Transcript {
                session, cursor, ..
            } => self.chat(session, |c| c.read(cursor)),
            Request::Tools {
                session,
                turn,
                controller_key,
                ..
            } => self.chat(session, |c| c.tools(turn, controller_key)),
            Request::Permissions { .. } => {
                let mut permissions: Vec<_> = self
                    .registry
                    .lock()
                    .unwrap()
                    .chats
                    .values()
                    .flat_map(Chat::pending_permissions)
                    .collect();
                permissions.sort_by_key(|r| (r.session, r.permission));
                Reply::PendingPermissions { permissions }
            }
            Request::Permission {
                session,
                turn,
                permission,
                controller_key,
                ..
            } => self.chat(session, |c| {
                c.inspect_permission(turn, permission, controller_key)
            }),
            Request::Catalog { .. } => {
                let profiles = tokio::task::spawn_blocking(|| {
                    ac_adapters::configured_terminals()
                        .map(|agent| crate::Harness {
                            id: agent.id.clone(),
                            name: agent.display_name.clone(),
                            available: ac_adapters::terminal_available(agent),
                        })
                        .collect()
                })
                .await;
                match profiles {
                    Ok(profiles) => Reply::Catalog { profiles },
                    Err(_) => Failure::ReadFailed.into(),
                }
            }
            Request::Watch {
                session,
                cursor,
                lease,
                viewport,
                ..
            } => {
                self.dispatch(
                    session,
                    cursor.map_or(Command::Snapshot, |offset| {
                        Command::Output(offset, viewport)
                    }),
                    lease,
                )
                .await
            }
            Request::Screen { session, .. } => self.dispatch(session, Command::Screen, None).await,
            Request::Output {
                session, cursor, ..
            } => {
                self.dispatch(session, Command::Output(cursor, None), None)
                    .await
            }
            Request::Apply {
                operation, change, ..
            } => self.apply(operation, change).await,
        }
    }

    fn admit(&self, id: Uuid, change: &Change) -> Result<(), Reply> {
        if id.is_nil() {
            return Err(Failure::BadRequest.into());
        }
        let encoded = serde_json::to_vec(change).map_err(|_| Reply::from(Failure::BadRequest))?;
        let fingerprint = Sha256::digest(encoded).into();
        let mut r = self.registry.lock().unwrap();
        if let Some(op) = r.operations.get(&id) {
            if op.fingerprint != fingerprint {
                return Err(Failure::OperationConflict.into());
            }
            return Err(op.result.clone().unwrap_or(Reply::Pending));
        }
        if r.shutting_down {
            return Err(Failure::ShuttingDown.into());
        }
        // Never evict an ID and execute an old keystroke a second time. Even
        // when admission is full the operator must be able to stop and drain.
        if r.operations.len() >= MAX_OPERATIONS {
            match change {
                Change::Stop { session, .. } if r.workers.contains_key(session) => {}
                Change::CloseConversation { session } if r.chats.contains_key(session) => {}
                Change::Shutdown {} if r.count() == 0 => {}
                _ => return Err(Failure::Capacity.into()),
            }
        }
        let mut refused = None;
        match change {
            Change::Launch { .. } | Change::OpenConversation { .. } => {
                if r.count() >= MAX_WORKERS {
                    refused = Some(Reply::from(Failure::Capacity));
                } else {
                    r.launching += 1;
                }
            }
            Change::Stop { session, lease } => {
                // Reserve at most one extra stop per worker after the normal
                // operation budget is exhausted. No new job can jump ahead.
                if let Some(worker) = r.workers.get_mut(session) {
                    if worker.stopping || worker.tx.capacity() == 0 {
                        return Err(Failure::Busy.into());
                    }
                    if let Err(reason) = worker.writer.validate(*lease) {
                        if r.operations.len() >= MAX_OPERATIONS {
                            return Err(reason.into());
                        }
                        refused = Some(reason.into());
                    } else {
                        worker.stopping = true;
                    }
                }
            }
            Change::CloseConversation { session } => {
                if let Some(chat) = r.chats.get(session)
                    && !chat.reserve_close()
                {
                    if r.operations.len() >= MAX_OPERATIONS {
                        return Err(Failure::Capacity.into());
                    }
                    refused = Some(Failure::Busy.into());
                }
            }
            Change::Shutdown {} if r.count() == 0 => r.shutting_down = true,
            Change::Shutdown {} => refused = Some(Failure::ActiveSessions.into()),
            _ => {}
        }
        r.operations.insert(
            id,
            Operation {
                fingerprint,
                result: refused.clone(),
            },
        );
        if let Some(reply) = refused {
            return Err(reply);
        }
        Ok(())
    }

    async fn apply(self: &Arc<Self>, id: Uuid, change: Change) -> Reply {
        if let Err(reply) = self.admit(id, &change) {
            return reply;
        }
        let result = match change {
            Change::OpenConversation { profile, cwd } => {
                let opened = match Profile::resolve(&profile) {
                    Ok(p) if p.surfaces().structured.is_some() && cwd.is_absolute() => p
                        .open(Target::Structured {
                            cwd: &cwd,
                            load: None,
                        })
                        .await
                        .map_err(|_| Failure::LaunchFailed)
                        .and_then(Chat::spawn),
                    Ok(_) => Err(Failure::BadRequest),
                    Err(_) => Err(Failure::UnsupportedProfile),
                };
                let mut registry = self.registry.lock().unwrap();
                registry.launching -= 1;
                match opened {
                    Err(reason) => reason.into(),
                    Ok(chat) => {
                        let conversation = chat.info();
                        registry.chats.insert(conversation.session, chat);
                        Reply::ConversationOpened {
                            host: self.instance,
                            conversation,
                        }
                    }
                }
            }
            Change::Prompt { session, text } => self.chat(session, |c| c.prompt(id, text, None)),
            Change::PromptInteractive {
                session,
                text,
                controller_key,
            } => self.chat(session, |c| c.prompt(id, text, Some(controller_key))),
            Change::ResolvePermission {
                session,
                turn,
                permission,
                controller_key,
                decision,
            } => self.chat(session, |c| {
                c.resolve_permission(turn, permission, controller_key, decision)
            }),
            Change::CancelTurn { session, turn } => self.chat(session, |c| c.cancel(turn)),
            Change::CloseConversation { session } => {
                let rx = self
                    .registry
                    .lock()
                    .unwrap()
                    .chats
                    .get(&session)
                    .map(Chat::close);
                match rx {
                    Some(rx) => {
                        let reply = rx.await.unwrap_or_else(|_| Failure::Interrupted.into());
                        self.registry.lock().unwrap().chats.remove(&session);
                        reply
                    }
                    None => Failure::UnknownConversation.into(),
                }
            }
            Change::Launch { profile, cwd } => {
                let opened = match Profile::resolve(&profile) {
                    Ok(p) if p.surfaces().terminal.is_some() && cwd.is_absolute() => p
                        .open(Target::Terminal(&cwd))
                        .await
                        .map_err(|_| Failure::LaunchFailed),
                    Ok(_) => Err(Failure::BadRequest),
                    Err(_) => Err(Failure::UnsupportedProfile),
                };
                self.install(opened)
            }
            Change::Acquire { session } => self.control(session, None),
            Change::Release { session, lease } => self.control(session, Some(lease)),
            Change::Keys {
                session,
                text,
                lease,
            } if !text.is_empty() && text.len() <= 16384 => {
                self.dispatch(session, Command::Keys(text), lease).await
            }
            Change::Resize {
                session,
                lease,
                rows,
                columns,
            } if (1..=300).contains(&rows) && (1..=500).contains(&columns) => {
                self.dispatch(session, Command::Resize(rows, columns), lease)
                    .await
            }
            Change::Stop { session, lease } => self.dispatch(session, Command::Stop, lease).await,
            Change::Shutdown {} => Reply::ShuttingDown,
            _ => Failure::BadRequest.into(),
        };
        let mut r = self.registry.lock().unwrap();
        r.operations.get_mut(&id).unwrap().result = Some(result.clone());
        result
    }

    fn chat(&self, session: Uuid, action: impl FnOnce(&Chat) -> Reply) -> Reply {
        match self.registry.lock().unwrap().chats.get(&session) {
            Some(chat) => action(chat),
            None => Failure::UnknownConversation.into(),
        }
    }

    fn install(self: &Arc<Self>, opened: Result<Session, Failure>) -> Reply {
        let mut r = self.registry.lock().unwrap();
        r.launching -= 1;
        let session = match opened {
            Ok(s) => s,
            Err(e) => return e.into(),
        };
        let Ok(id) = Uuid::parse_str(session.key().id()) else {
            return Failure::LaunchFailed.into();
        };
        if r.workers.contains_key(&id) {
            return Failure::LaunchFailed.into();
        }
        let terminal = Terminal {
            session: id,
            profile: session.key().profile().into(),
            transport: "pty".into(),
        };
        let (tx, rx) = mpsc::channel(16);
        r.workers.insert(
            id,
            Worker {
                terminal: terminal.clone(),
                tx,
                stopping: false,
                writer: Writer::default(),
            },
        );
        drop(r);
        let host = self.clone();
        tokio::spawn(async move {
            let result = tokio::spawn(run(session, rx)).await;
            host.registry.lock().unwrap().workers.remove(&id);
            if let Ok(Some((tx, reply))) = result {
                let _ = tx.send(reply);
            }
        });
        Reply::Started {
            host: self.instance,
            terminal,
        }
    }

    fn control(&self, session: Uuid, release: Option<Uuid>) -> Reply {
        match self.registry.lock().unwrap().workers.get_mut(&session) {
            Some(w) if w.stopping => Failure::Busy.into(),
            Some(w) => w.writer.change(release),
            None => Failure::UnknownTerminal.into(),
        }
    }

    async fn dispatch(&self, session: Uuid, command: Command, lease: Option<Uuid>) -> Reply {
        let (response, rx) = oneshot::channel();
        {
            let mut r = self.registry.lock().unwrap();
            let Some(worker) = r.workers.get_mut(&session) else {
                return Failure::UnknownTerminal.into();
            };
            if worker.stopping && !matches!(command, Command::Stop) {
                return Failure::Busy.into();
            }
            // Stop already reserved the worker under this lock in admit().
            let validate = match command {
                Command::Stop => false,
                Command::Keys(_) | Command::Resize(..) => true,
                _ => lease.is_some(),
            };
            if validate && let Err(reason) = worker.writer.validate(lease) {
                return reason.into();
            }
            if let Err(e) = worker.tx.try_send(Job { command, response }) {
                return match e {
                    mpsc::error::TrySendError::Closed(_) => Failure::UnknownTerminal,
                    mpsc::error::TrySendError::Full(_) => Failure::Busy,
                }
                .into();
            }
        }
        rx.await.unwrap_or_else(|_| Failure::OutcomeUnknown.into())
    }
}

async fn run(
    mut session: Session,
    mut rx: mpsc::Receiver<Job>,
) -> Option<(oneshot::Sender<Reply>, Reply)> {
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_resize = None;
    loop {
        let job = tokio::select! {
            _=tick.tick()=>match session.terminal_exit() {
                Ok(None)=>continue,
                _=>return None,
            },
            job=rx.recv()=>job?,
        };
        // ConPTY resize is out of band. A reader following a different
        // controller needs new geometry even when no bytes were produced.
        let command = match job.command {
            Command::Output(_, Some(size)) if last_resize.is_some_and(|s| s != size) => {
                Command::Snapshot
            }
            other => other,
        };
        let reply = match command {
            Command::Snapshot => session
                .terminal_snapshot()
                .map(|s| Reply::Snapshot {
                    rows: s.rows,
                    columns: s.columns,
                    alternate: s.alternate,
                    data: s.data,
                    end: s.end,
                })
                .unwrap_or_else(|_| Failure::ReadFailed.into()),
            Command::Screen => session
                .screen()
                .map(|text| Reply::Screen { text })
                .unwrap_or_else(|_| Failure::ReadFailed.into()),
            Command::Output(cursor, _) => session
                .output_since(cursor)
                .map(|out| Reply::Output {
                    start: out.start,
                    end: out.end,
                    gap: out.gap,
                    bytes: out.bytes,
                })
                .unwrap_or_else(|_| Failure::ReadFailed.into()),
            Command::Keys(text) => match session.submit(Input::Keys(&text)).await {
                Ok(_) => Reply::KeysWritten,
                Err(_) => Failure::OutcomeUnknown.into(),
            },
            Command::Resize(rows, columns) => match session.resize(rows, columns) {
                Ok(()) => {
                    last_resize = Some((rows, columns));
                    Reply::Resized
                }
                Err(_) => Failure::ResizeFailed.into(),
            },
            Command::Stop => {
                let status = match session.close().await {
                    Ok(()) => Reply::Stopped,
                    Err(_) => Failure::OutcomeUnknown.into(),
                };
                return Some((job.response, status));
            }
        };
        let _ = job.response.send(reply);
    }
}
