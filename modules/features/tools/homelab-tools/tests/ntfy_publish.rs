mod common;

use common::{Response, Stub, TempDir};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn homelab_tools() -> Command {
    Command::new(env!("CARGO_BIN_EXE_homelab-tools"))
}

fn publish_cmd(url: &str, spool: &Path, extra: &[&str]) -> Command {
    let mut cmd = homelab_tools();
    cmd.args([
        "ntfy",
        "publish",
        "--topic",
        "musique",
        "--title",
        "Titre",
        "--tags",
        "warning",
        "--priority",
        "high",
    ]);
    cmd.args(extra);
    cmd.env("NTFY_URL", url);
    cmd.env("NTFY_SPOOL_DIR", spool);
    // Même chemin nominal que l'ancien bash, sans les 8 s d'attentes.
    cmd.env("NTFY_ATTEMPT_DELAYS", "0 0 0 0");
    cmd
}

fn run_with_stdin(mut cmd: Command, body: &[u8]) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn homelab-tools");
    child.stdin.take().unwrap().write_all(body).unwrap();
    child.wait_with_output().unwrap()
}

fn spool_msg_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "msg"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn publish_posts_exact_headers_and_body_and_exits_zero() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("ntfy-ok");
    let out = run_with_stdin(
        publish_cmd(
            &stub.url(),
            spool.path(),
            &["--click", "https://navidrome.hyper.logikdev.fr"],
        ),
        "corps 🎼 multi\nligne".as_bytes(),
    );

    assert!(
        out.status.success(),
        "stderr : {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let requests = stub.requests_to("/musique");
    assert_eq!(requests.len(), 1, "une seule tentative sur un POST accepté");
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.headers.get("title").map(String::as_str),
        Some("Titre")
    );
    assert_eq!(
        request.headers.get("tags").map(String::as_str),
        Some("warning")
    );
    assert_eq!(
        request.headers.get("priority").map(String::as_str),
        Some("high")
    );
    assert_eq!(
        request.headers.get("click").map(String::as_str),
        Some("https://navidrome.hyper.logikdev.fr")
    );
    assert_eq!(request.body, "corps 🎼 multi\nligne".as_bytes());
    assert_eq!(
        spool_msg_files(spool.path()).len(),
        0,
        "rien à mettre en attente quand la publication réussit"
    );
}

#[test]
fn click_and_actions_come_from_the_environment() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("ntfy-env");
    let mut cmd = publish_cmd(&stub.url(), spool.path(), &[]);
    cmd.env("NTFY_CLICK", "https://home.hyper.logikdev.fr");
    cmd.env(
        "NTFY_ACTIONS",
        "view, Grafana, https://grafana.hyper.logikdev.fr",
    );
    let out = run_with_stdin(cmd, b"x");

    assert!(out.status.success());
    let request = &stub.requests_to("/musique")[0];
    assert_eq!(
        request.headers.get("click").map(String::as_str),
        Some("https://home.hyper.logikdev.fr")
    );
    assert_eq!(
        request.headers.get("actions").map(String::as_str),
        Some("view, Grafana, https://grafana.hyper.logikdev.fr")
    );
}

#[test]
fn flags_override_the_environment() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("ntfy-flags");
    let mut cmd = publish_cmd(
        &stub.url(),
        spool.path(),
        &["--click", "https://flag.example"],
    );
    cmd.env("NTFY_CLICK", "https://env.example");
    let out = run_with_stdin(cmd, b"x");

    assert!(out.status.success());
    let request = &stub.requests_to("/musique")[0];
    assert_eq!(
        request.headers.get("click").map(String::as_str),
        Some("https://flag.example")
    );
}

#[test]
fn http_error_spools_the_message_byte_for_byte_and_still_exits_zero() {
    let stub = Stub::start(|_| Response {
        status: 503,
        headers: Vec::new(),
        body: b"down".to_vec(),
    });
    let spool = TempDir::new("ntfy-spool");
    let out = run_with_stdin(
        publish_cmd(&stub.url(), spool.path(), &["--click", "https://x.example"]),
        b"corps",
    );

    assert!(
        out.status.success(),
        "un notifieur qui tue son appelant serait pire qu'une alerte en retard"
    );
    let files = spool_msg_files(spool.path());
    assert_eq!(files.len(), 1, "503 doit spooler");
    let raw = fs::read(&files[0]).unwrap();
    let expected = "Topic: musique\nTitle: Titre\nPriority: high\nTags: warning\nClick: https://x.example\n\ncorps";
    assert_eq!(String::from_utf8_lossy(&raw), expected);
    assert!(
        !fs::read_dir(spool.path())
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|ext| ext == "part")),
        "le rename .part -> .msg doit être la seule trace"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("mis en attente"),
        "stderr attendu : {stderr}"
    );
}

#[test]
fn http_404_is_a_failure_like_curl_f() {
    let stub = Stub::start(|_| Response {
        status: 404,
        headers: Vec::new(),
        body: b"no such topic".to_vec(),
    });
    let spool = TempDir::new("ntfy-404");
    let out = run_with_stdin(publish_cmd(&stub.url(), spool.path(), &[]), b"x");

    assert!(out.status.success());
    assert_eq!(
        spool_msg_files(spool.path()).len(),
        1,
        "un rejet ACL (4xx) doit être traité comme un échec, pas comme une livraison"
    );
}

#[test]
fn unwritable_spool_is_loud_but_never_kills_the_caller() {
    let stub = Stub::start(|_| Response {
        status: 503,
        headers: Vec::new(),
        body: b"down".to_vec(),
    });
    let root = TempDir::new("ntfy-lost");
    let missing = root.path().join("absent");
    let out = run_with_stdin(publish_cmd(&stub.url(), &missing, &[]), b"x");

    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("MESSAGE PERDU"),
        "la perte doit être bruyante, stderr attendu : {stderr}"
    );
}
