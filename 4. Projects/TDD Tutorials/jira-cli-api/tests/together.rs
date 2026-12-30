use std::{path::Path, process::Command, sync::Arc};

use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use my_jira::{api, db::JiraDatabase};
use serde_json::{json, Value};
use tower::ServiceExt;

/// Runs the real program. Returns whether it succeeded, and what it printed.
fn jira(file: &Path, args: &[&str]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_jira"))
        .arg("--file")
        .arg(file)
        .args(args)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (output.status.success(), text(output.stdout), text(output.stderr))
}

fn empty_db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("db.json");
    std::fs::write(&file, r#"{ "last_item_id": 0, "epics": {}, "stories": {} }"#).unwrap();
    (dir, file)
}

#[tokio::test]
async fn the_cli_and_the_api_should_share_their_data() {
    let (_dir, file) = empty_db();
    let app = api::router(Arc::new(JiraDatabase::new(file.to_str().unwrap().to_owned())));

    // Written by the CLI, read by the API ...
    assert!(jira(&file, &["epic", "add", "Launch the site", "-p", "high"]).0);
    let request = Request::get("/epics").body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let epics: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(epics[0]["name"], "Launch the site");

    // ... changed by the API, read by the CLI.
    let request = Request::patch("/epics/1")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "status": "Closed" }).to_string()))
        .unwrap();
    app.oneshot(request).await.unwrap();
    let (_, stdout, _) = jira(&file, &["--json", "epic", "show", "1"]);
    let epic: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(epic["status"], "Closed");
}

#[test]
fn failures_should_go_to_stderr_with_a_failing_exit_code() {
    let (_dir, file) = empty_db();
    let (success, stdout, stderr) = jira(&file, &["epic", "show", "7"]);
    assert!(!success);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "Error: epic 7 does not exist\n");
}

#[test]
fn piped_output_should_have_no_colour_codes() {
    let (_dir, file) = empty_db();
    let (_, stdout, _) = jira(&file, &["epic", "add", "Launch"]);
    assert!(stdout.contains("OPEN") && !stdout.contains('\x1b'), "{stdout:?}");
}
