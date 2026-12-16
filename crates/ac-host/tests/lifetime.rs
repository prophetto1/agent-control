//! Real Windows pipes, independent CLI clients, and two ConPTY process trees.
//! No installed harness can be selected by this fixture.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    windows::entry();
}

#[cfg(windows)]
#[path = "support/conversation.rs"]
mod conversation;

#[cfg(windows)]
mod windows {
    use ac_host::{Change, Endpoint, Failure, Reply, Request, cli};
    use std::{
        io::{BufRead, Write},
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        path::Path,
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };
    use uuid::Uuid;
    use windows_sys::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    };

    const WAIT: Duration = Duration::from_secs(8);
    struct Guard(Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn fixture() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--sleeper")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let p = std::process::id();
        std::fs::write(format!("{p}.child"), child.id().to_string()).unwrap();
        std::thread::spawn(move || {
            for n in 0..500 {
                println!("worker-{p}-tick-{n}");
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_millis(60));
            }
            std::process::exit(9)
        });
        for line in std::io::stdin().lock().lines() {
            let value = line.unwrap();
            if value == "exit" {
                break;
            }
            let mut log = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(format!("{p}.keys"))
                .unwrap();
            writeln!(log, "{value}").unwrap();
        }
        // The host must clean up the descendant, including on a natural exit.
        let _ = child.try_wait();
    }

    pub fn entry() {
        let mut args: Vec<_> = std::env::args().skip(1).collect();
        if args == ["acp"] && std::env::current_exe().unwrap().ends_with("hermes.exe") {
            return crate::conversation::serve();
        }
        // The real CLI starts its own executable with the single argument
        // "serve". Give this disposable executable only the isolated endpoint.
        if args == ["serve"] {
            args.insert(0, std::env::var("AC_TEST_PIPE_ID").unwrap());
        }
        if args.first().is_some_and(|a| a == "--sleeper") {
            std::thread::sleep(Duration::from_secs(35));
            return;
        }
        if std::env::args()
            .next()
            .unwrap()
            .to_lowercase()
            .ends_with("grok.exe")
        {
            return fixture();
        }
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                if let Some(id) = args.first() {
                    let ep = Endpoint::isolated(id.parse().unwrap()).unwrap();
                    cli::run(ep, args[1..].to_owned()).await.unwrap();
                } else {
                    exercise().await;
                }
            })
    }

    fn server(dir: &Path, id: Uuid) -> Guard {
        Guard(
            Command::new(std::env::current_exe().unwrap())
                .args([id.to_string(), "serve".into()])
                .current_dir(dir)
                .env("PATH", dir)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap(),
        )
    }
    pub(super) fn client(id: Uuid, args: &[&str]) -> Reply {
        client_input(id, args, "")
    }
    pub(super) fn client_input(id: Uuid, args: &[&str], stdin: &str) -> Reply {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg(id.to_string())
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    async fn wait_ready(ep: &Endpoint, server: &mut Guard) -> Uuid {
        let until = Instant::now() + WAIT;
        loop {
            if let Ok(Reply::Running { host, .. }) = ep.request(Request::List {}).await {
                return host;
            }
            assert!(
                server.0.try_wait().unwrap().is_none() && Instant::now() < until,
                "isolated host failed to start"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }
    fn wait_stopped(server: &mut Guard) {
        let until = Instant::now() + WAIT;
        loop {
            if let Some(status) = server.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    pub(super) fn request(host: Uuid, change: Change) -> Request {
        Request::Apply {
            host,
            change,
            operation: Uuid::new_v4(),
        }
    }
    fn launched(response: Reply) -> Uuid {
        let Reply::Started { terminal, .. } = response else {
            panic!("launch failed: {response:?}")
        };
        assert_eq!(terminal.profile, "grok-build");
        assert_eq!(terminal.transport, "pty");
        terminal.session
    }
    fn watch(pid: u32) -> OwnedHandle {
        // SAFETY: only request wait access and adopt each successful handle once.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            assert!(!handle.is_null());
            OwnedHandle::from_raw_handle(handle)
        }
    }
    fn state(handles: &[OwnedHandle], exited: bool) {
        for handle in handles {
            // SAFETY: the waitable process handle stays open during the wait.
            let code = unsafe {
                WaitForSingleObject(handle.as_raw_handle(), if exited { 3000 } else { 0 })
            };
            assert_eq!(code, if exited { WAIT_OBJECT_0 } else { WAIT_TIMEOUT });
        }
    }
    fn tick(endpoint: Uuid, host: Uuid, session: Uuid) -> (u32, u32) {
        let until = Instant::now() + WAIT;
        loop {
            let screen = client(
                endpoint,
                &["screen", &host.to_string(), &session.to_string()],
            );
            if let Reply::Screen { text } = screen {
                for line in text.lines().rev() {
                    if let Some((pid, n)) = line
                        .trim()
                        .strip_prefix("worker-")
                        .and_then(|l| l.split_once("-tick-"))
                        && let (Ok(pid), Ok(n)) = (pid.parse(), n.parse())
                    {
                        return (pid, n);
                    }
                }
            }
            assert!(Instant::now() < until, "no counter on rendered screen");
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    fn tree(dir: &Path, pid: u32) -> [OwnedHandle; 2] {
        let descendant = std::fs::read_to_string(dir.join(format!("{pid}.child"))).unwrap();
        [watch(pid), watch(descendant.parse().unwrap())]
    }
    async fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::copy(std::env::current_exe().unwrap(), root.join("grok.exe")).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), root.join("hermes.exe")).unwrap();
        let ns = Uuid::new_v4();
        let ep = Endpoint::isolated(ns).unwrap();
        let mut srv = server(root, ns);
        let host = wait_ready(&ep, &mut srv).await;
        let h = host.to_string();
        assert!(ep.serve().await.is_err(), "second host was admitted");
        let first = client(ns, &["launch", &h, "grok", root.to_str().unwrap()]);
        let a = launched(first);
        crate::conversation::exercise(&ep, host, ns, root, a).await;
        let launch = request(
            host,
            Change::Launch {
                profile: "grok-build".into(),
                cwd: root.to_owned(),
            },
        );
        let b = launched(ep.request(launch.clone()).await.unwrap());
        assert_eq!(b, launched(ep.request(launch).await.unwrap()));
        assert_ne!(a, b);
        let moved = client(ns, &["list"]);
        let Reply::Running { terminals, .. } = moved else {
            panic!()
        };
        assert_eq!(terminals.len(), 2);
        let (pa, na) = tick(ns, host, a);
        let (pb, nb) = tick(ns, host, b);
        let ta = tree(root, pa);
        let tb = tree(root, pb);
        let Reply::Output { end, .. } = ep
            .request(Request::Output {
                host,
                session: a,
                cursor: 0,
            })
            .await
            .unwrap()
        else {
            panic!()
        };
        // Every client subprocess has exited. No client pipe is held open.
        std::thread::sleep(Duration::from_millis(420));
        let (pa2, na2) = tick(ns, host, a);
        let (pb2, nb2) = tick(ns, host, b);
        assert_eq!((pa2, pb2), (pa, pb));
        assert!(na2 > na && nb2 > nb);
        let Reply::Output {
            start,
            end: next,
            gap,
            bytes,
        } = ep
            .request(Request::Output {
                host,
                session: a,
                cursor: end,
            })
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(start, end);
        assert!(!gap && next > start && next - start == bytes.len() as u64);
        assert_eq!(
            ep.request(request(host, Change::Shutdown {}))
                .await
                .unwrap(),
            Failure::ActiveSessions.into()
        );
        assert_eq!(
            client(ns, &["resize", &h, &a.to_string(), "25", "102"]),
            Reply::Resized
        );
        assert_eq!(
            ep.request(request(
                host,
                Change::Resize {
                    session: a,
                    lease: None,
                    rows: 0,
                    columns: 100
                }
            ))
            .await
            .unwrap(),
            Failure::BadRequest.into()
        );
        let Reply::Catalog { profiles } = ep.request(Request::Catalog { host }).await.unwrap()
        else {
            panic!()
        };
        assert!(profiles.iter().any(|p| p.id == "grok-build" && p.available));
        let acquire = request(host, Change::Acquire { session: a });
        let Reply::Granted { lease } = ep.request(acquire.clone()).await.unwrap() else {
            panic!()
        };
        assert_eq!(ep.request(acquire).await.unwrap(), Reply::Granted { lease });
        for change in [
            Change::Acquire { session: a },
            Change::Resize {
                session: a,
                rows: 30,
                columns: 50,
                lease: None,
            },
            Change::Keys {
                session: a,
                text: "forbidden".into(),
                lease: None,
            },
            Change::Stop {
                session: a,
                lease: None,
            },
        ] {
            assert_eq!(
                ep.request(request(host, change)).await.unwrap(),
                Failure::ControlBusy.into()
            );
        }
        let watch = |cursor, lease| Request::Watch {
            host,
            session: a,
            cursor,
            lease,
            viewport: Some((25, 102)),
        };
        let Reply::Snapshot {
            rows,
            columns,
            end,
            data,
            ..
        } = ep.request(watch(None, None)).await.unwrap()
        else {
            panic!()
        };
        assert_eq!((rows, columns), (25, 102));
        assert!(data.contains("worker-"));
        assert!(matches!(
            ep.request(Request::Watch {
                host,
                session: a,
                cursor: Some(end),
                lease: None,
                viewport: Some((24, 80))
            })
            .await
            .unwrap(),
            Reply::Snapshot {
                rows: 25,
                columns: 102,
                ..
            }
        ));
        assert!(
            matches!(ep.request(watch(Some(end), Some(lease))).await.unwrap(),
            Reply::Output { start, gap: false, .. } if start == end)
        );
        assert_eq!(
            ep.request(request(
                host,
                Change::Stop {
                    session: b,
                    lease: Some(lease)
                }
            ))
            .await
            .unwrap(),
            Failure::ControlLost.into()
        );
        let op = Uuid::new_v4();
        let input = Request::Apply {
            host,
            operation: op,
            change: Change::Keys {
                session: a,
                lease: Some(lease),
                text: "literal $x & %test%\r".into(),
            },
        };
        let (x, y) = tokio::join!(ep.request(input.clone()), ep.request(input.clone()));
        let responses = [x.unwrap(), y.unwrap()];
        assert!(responses.contains(&Reply::KeysWritten));
        assert!(
            responses
                .iter()
                .all(|r| matches!(r, Reply::KeysWritten | Reply::Pending))
        );
        assert_eq!(ep.request(input.clone()).await.unwrap(), Reply::KeysWritten);
        assert_eq!(
            ep.request(Request::Apply {
                host,
                operation: op,
                change: Change::Stop {
                    session: b,
                    lease: None
                }
            })
            .await
            .unwrap(),
            Failure::OperationConflict.into()
        );
        let until = Instant::now() + WAIT;
        let keys = root.join(format!("{pa}.keys"));
        while !keys.exists() {
            assert!(Instant::now() < until, "keys not received");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            ep.request(request(host, Change::Release { session: a, lease }))
                .await
                .unwrap(),
            Reply::Released
        );
        assert_eq!(
            ep.request(watch(None, Some(lease))).await.unwrap(),
            Failure::ControlLost.into()
        );
        assert_eq!(
            ep.request(request(
                host,
                Change::Stop {
                    session: a,
                    lease: Some(lease)
                }
            ))
            .await
            .unwrap(),
            Failure::ControlLost.into()
        );
        assert_eq!(client(ns, &["stop", &h, &a.to_string()]), Reply::Stopped);
        state(&ta, true);
        state(&tb, false);
        assert_eq!(
            std::fs::read_to_string(keys).unwrap(),
            "literal $x & %test%\n"
        );
        assert!(!root.join(format!("{pb}.keys")).exists());
        assert_eq!(
            ep.request(Request::Screen { host, session: a })
                .await
                .unwrap(),
            Failure::UnknownTerminal.into()
        );
        assert!(tick(ns, host, b).1 > nb);
        assert_eq!(
            ep.request(request(
                host,
                Change::Keys {
                    session: b,
                    lease: None,
                    text: "exit\r".into()
                }
            ))
            .await
            .unwrap(),
            Reply::KeysWritten
        );
        state(&tb, true);
        let until = Instant::now() + WAIT;
        while ep.request(Request::List {}).await.unwrap()
            != (Reply::Running {
                host,
                terminals: vec![],
            })
        {
            assert!(Instant::now() < until);
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(client(ns, &["shutdown", &h]), Reply::ShuttingDown);
        wait_stopped(&mut srv);
        let mut second = server(root, ns);
        let new = wait_ready(&ep, &mut second).await;
        assert_ne!(host, new);
        assert_eq!(ep.request(input).await.unwrap(), Failure::StaleHost.into());
        assert_eq!(
            ep.request(request(new, Change::Shutdown {})).await.unwrap(),
            Reply::ShuttingDown
        );
        wait_stopped(&mut second);
        // A caller capturing a background launcher's pipes must receive EOF
        // before shutdown. Limit the wait and also clean up on regression.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = Command::new(std::env::current_exe().unwrap())
                .args([ns.to_string(), "start".to_string()])
                .env("AC_TEST_PIPE_ID", ns.to_string())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .unwrap();
            let _ = tx.send(out);
        });
        let captured = rx.recv_timeout(WAIT);
        let status = ep.request(Request::List {}).await.unwrap();
        let Reply::Running {
            host: background, ..
        } = status
        else {
            panic!("background host missing")
        };
        assert_eq!(
            ep.request(request(background, Change::Shutdown {}))
                .await
                .unwrap(),
            Reply::ShuttingDown
        );
        let output = captured.expect("the detached host inherited the client's output pipes");
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<Reply>(&output.stdout).unwrap(),
            status
        );
        dir.close().unwrap();
        println!(
            "PASS: two ConPTY trees, client exit, live counters, output cursor, exact keys, independent stop, natural exit, stale host rejection"
        );
    }
}
