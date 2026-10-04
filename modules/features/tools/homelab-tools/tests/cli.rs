use std::process::Command;

fn homelab_tools() -> Command {
    Command::new(env!("CARGO_BIN_EXE_homelab-tools"))
}

fn combined_output(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn help_exits_zero_and_names_the_tool() {
    let out = homelab_tools().arg("--help").output().unwrap();
    assert!(out.status.success(), "--help doit sortir en 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("homelab-tools"),
        "l'aide doit nommer l'outil, obtenu : {stdout}"
    );
}

#[test]
fn version_prints_package_version() {
    let out = homelab_tools().arg("--version").output().unwrap();
    assert!(out.status.success(), "--version doit sortir en 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout.trim(),
        format!("homelab-tools {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn freeleech_farmer_subcommand_exposes_dry_run() {
    let out = homelab_tools()
        .args(["freeleech-farmer", "--help"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "freeleech-farmer --help doit sortir en 0"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("--dry-run"),
        "l'aide de freeleech-farmer doit exposer --dry-run, obtenu : {stdout}"
    );
}

#[test]
fn ntfy_subcommand_exposes_publish_and_drain() {
    let out = homelab_tools().args(["ntfy", "--help"]).output().unwrap();
    assert!(out.status.success(), "ntfy --help doit sortir en 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("publish") && stdout.contains("drain"),
        "l'aide de ntfy doit exposer publish et drain, obtenu : {stdout}"
    );
}

#[test]
fn ntfy_publish_exposes_the_header_flags() {
    let out = homelab_tools()
        .args(["ntfy", "publish", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success(), "ntfy publish --help doit sortir en 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--topic",
        "--title",
        "--tags",
        "--priority",
        "--click",
        "--actions",
    ] {
        assert!(
            stdout.contains(flag),
            "{flag} manquant dans l'aide de ntfy publish : {stdout}"
        );
    }
}

#[test]
fn classique_reaper_subcommand_is_available() {
    let out = homelab_tools()
        .args(["classique-reaper", "--help"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "classique-reaper --help doit sortir en 0"
    );
}

#[test]
fn no_args_shows_usage_and_fails() {
    let out = homelab_tools().output().unwrap();
    assert!(
        !out.status.success(),
        "un appel sans argument doit échouer bruyamment"
    );
    let output = combined_output(&out);
    assert!(
        output.contains("Usage") || output.contains("usage"),
        "l'aide ou l'usage doit être affiché, obtenu : {output}"
    );
}
