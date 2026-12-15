//! The server binary stops on SIGTERM, as `docker stop` sends it.

use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn sigterm_closes_the_database_and_exits_at_once() {
    let dir = std::env::temp_dir().join(format!("earmark-shutdown-{}", std::process::id()));
    let (books, data) = (dir.join("books"), dir.join("data"));
    std::fs::create_dir_all(&books).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_earmark-server"))
        .env("LIBRARY_DIRS", &books)
        .env("DATA_DIR", &data)
        .env("HF_HOME", dir.join("hf"))
        .env("PORT", "0")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(server.stderr.take().unwrap()).lines();
    assert!(
        log.by_ref().any(|l| l.unwrap().starts_with("listening on")),
        "the server didn't start"
    );
    let stopping = Instant::now();
    let kill = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let status = loop {
        if let Some(status) = server.try_wait().unwrap() {
            break status;
        }
        if stopping.elapsed() > Duration::from_secs(5) {
            server.kill().ok();
            panic!("still running 5 s after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "{status}");
    // A closed database leaves no write-ahead log behind.
    assert!(data.join("earmark.db").exists());
    assert!(!data.join("earmark.db-wal").exists());
    std::fs::remove_dir_all(&dir).ok();
}
