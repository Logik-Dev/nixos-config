mod common;

use common::{Response, Stub, TempDir};
use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

fn homelab_tools() -> Command {
    Command::new(env!("CARGO_BIN_EXE_homelab-tools"))
}

fn drain_cmd(url: &str, spool: &Path, textfile: &Path) -> Command {
    let mut cmd = homelab_tools();
    cmd.args(["ntfy", "drain"]);
    cmd.env("NTFY_URL", url);
    cmd.env("NTFY_SPOOL_DIR", spool);
    cmd.env("NTFY_TEXTFILE_DIR", textfile);
    cmd
}

fn run(mut cmd: Command) -> Output {
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

fn write_spool(path: &Path, name: &str, content: &str, age: Option<Duration>) {
    let file = path.join(name);
    fs::write(&file, content).unwrap();
    if let Some(age) = age {
        let handle = fs::File::options().write(true).open(&file).unwrap();
        handle
            .set_modified(SystemTime::now() - age)
            .expect("set_modified");
    }
}

fn metric(prom: &str, name: &str) -> u64 {
    prom.lines()
        .find_map(|line| line.strip_prefix(&format!("{name} ")))
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("métrique {name} absente de :\n{prom}"))
}

#[test]
fn drain_replays_valid_messages_verbatim_then_removes_them() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("drain-ok");
    let textfile = spool.path().join("textfile");
    write_spool(
        spool.path(),
        "1700000000-1-1.msg",
        "Topic: backup-verify\nTitle: Backup verify\nPriority: default\nTags: white_check_mark\nClick: https://home.example\nActions: view, Grafana, https://grafana.example\n\n✅ corps 🎼",
        None,
    );
    let out = run(drain_cmd(&stub.url(), spool.path(), &textfile));

    assert!(
        out.status.success(),
        "stderr : {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let requests = stub.requests_to("/backup-verify");
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.headers.get("title").map(String::as_str),
        Some("Backup verify")
    );
    assert_eq!(
        request.headers.get("click").map(String::as_str),
        Some("https://home.example")
    );
    assert_eq!(
        request.headers.get("actions").map(String::as_str),
        Some("view, Grafana, https://grafana.example")
    );
    assert_eq!(request.body, "✅ corps 🎼".as_bytes());
    assert!(
        !spool.path().join("1700000000-1-1.msg").exists(),
        "un message rejoué est supprimé"
    );
    let prom = fs::read_to_string(textfile.join("ntfy-spool.prom")).unwrap();
    assert_eq!(metric(&prom, "ntfy_spool_pending"), 0);
    assert_eq!(metric(&prom, "ntfy_spool_oldest_age_seconds"), 0);
    assert!(metric(&prom, "ntfy_spool_drain_timestamp_seconds") > 1_700_000_000);
    assert!(prom.contains("# TYPE ntfy_spool_pending gauge"));
}

#[test]
fn drain_quarantines_unreadable_files_and_purges_only_stale_parts() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("drain-bad");
    let textfile = spool.path().join("textfile");
    write_spool(
        spool.path(),
        "1700000001-1-1.msg",
        "Title: sans topic\nPriority: low\n\nx",
        None,
    );
    write_spool(
        spool.path(),
        "1700000002-1-2.part",
        "orphelin",
        Some(Duration::from_secs(2 * 3600)),
    );
    write_spool(spool.path(), "1700000003-1-3.part", "frais", None);
    let out = run(drain_cmd(&stub.url(), spool.path(), &textfile));

    assert!(out.status.success());
    assert!(spool.path().join("1700000001-1-1.msg.bad").exists());
    assert!(!spool.path().join("1700000001-1-1.msg").exists());
    assert!(
        !spool.path().join("1700000002-1-2.part").exists(),
        "un .part de plus d'une heure ne sera jamais complété"
    );
    assert!(
        spool.path().join("1700000003-1-3.part").exists(),
        "un .part frais peut encore être renommé par son écrivain"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("illisible"), "stderr attendu : {stderr}");
}

#[test]
fn drain_keeps_messages_when_publishing_fails_and_reports_pending() {
    // Port fermé : refus de connexion immédiat, pas de retry côté drain.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let spool = TempDir::new("drain-down");
    let textfile = spool.path().join("textfile");
    write_spool(
        spool.path(),
        "1700000000-1-1.msg",
        "Topic: musique\nTitle: Musique\nPriority: low\nTags: note\n\ncorps",
        Some(Duration::from_secs(3600)),
    );
    let out = run(drain_cmd(
        &format!("http://{addr}"),
        spool.path(),
        &textfile,
    ));

    assert!(
        out.status.success(),
        "le drain ne doit pas échouer sur un POST raté"
    );
    assert!(
        spool.path().join("1700000000-1-1.msg").exists(),
        "un message non publié doit rester dans le spool"
    );
    let prom = fs::read_to_string(textfile.join("ntfy-spool.prom")).unwrap();
    assert_eq!(metric(&prom, "ntfy_spool_pending"), 1);
    let oldest = metric(&prom, "ntfy_spool_oldest_age_seconds");
    assert!(
        (3500..=3700).contains(&oldest),
        "oldest_age attendu autour de 3600 s, obtenu {oldest}"
    );
}

#[test]
fn drain_keeps_a_rejected_message_for_the_next_pass() {
    let stub = Stub::start(|_| Response {
        status: 404,
        headers: Vec::new(),
        body: b"no such topic".to_vec(),
    });
    let spool = TempDir::new("drain-404");
    let textfile = spool.path().join("textfile");
    write_spool(
        spool.path(),
        "1700000000-1-1.msg",
        "Topic: a\nTitle: A\nPriority: low\nTags: x\n\ncorps",
        None,
    );
    let out = run(drain_cmd(&stub.url(), spool.path(), &textfile));

    assert!(out.status.success());
    assert!(spool.path().join("1700000000-1-1.msg").exists());
    let prom = fs::read_to_string(textfile.join("ntfy-spool.prom")).unwrap();
    assert_eq!(metric(&prom, "ntfy_spool_pending"), 1);
}

#[test]
fn drain_exits_nonzero_only_when_metrics_cannot_be_written() {
    let stub = Stub::start(|_| Response::ok(""));
    let spool = TempDir::new("drain-metrics");
    let blocker = spool.path().join("blocker");
    fs::write(&blocker, "fichier, pas un dossier").unwrap();
    let out = run(drain_cmd(&stub.url(), spool.path(), &blocker.join("sub")));

    assert!(
        !out.status.success(),
        "sans métriques le dead-man serait aveugle : l'unité doit pouvoir échouer"
    );
}
