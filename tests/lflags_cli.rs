use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap()
}

#[test]
fn generates_flags_from_models_json_and_feeds_lchat_k() {
    let models_json = read_fixture("models/eden_sample.json");
    let mut lf = Command::new(env!("CARGO_BIN_EXE_lflags"))
        .args(["--provider", "openai-chat", "--base-url", "https://api.edenai.run/v3", "gemini-4-neon"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    lf.stdin.take().unwrap().write_all(models_json.as_bytes()).unwrap();
    let out = lf.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));

    let flags_text = String::from_utf8_lossy(&out.stdout);
    assert!(flags_text.contains("# context=1048576 max_output=65536 schema=true reasoning=true tools=true inputs=text,image"));
    assert!(flags_text.contains("--provider openai-chat"));
    assert!(flags_text.contains("--base-url https://api.edenai.run/v3"));
    assert!(flags_text.contains("--model gemini-4-neon"));
    assert!(flags_text.contains("# --reasoning-effort medium"));

    let tmp_path = std::env::temp_dir().join(format!("llmutils_test_{}.flags", std::process::id()));
    let enabled_flags = flags_text.replace("# --reasoning-effort medium", "--reasoning-effort medium");
    fs::write(&tmp_path, enabled_flags.as_bytes()).unwrap();

    let dry = Command::new(env!("CARGO_BIN_EXE_lchat"))
        .args(["-K", tmp_path.to_str().unwrap(), "--dry-run", "hello"])
        .env_remove("LLMUTILS_MODEL")
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("POST https://api.edenai.run/v3/chat/completions"));
    assert!(stderr.contains("\"model\":\"gemini-4-neon\""));
    assert!(stderr.contains("\"reasoning_effort\":\"medium\""));

    let overridden = Command::new(env!("CARGO_BIN_EXE_lchat"))
        .args(["--dry-run", "-m", "override-model", "hello"])
        .env("LLMUTILS_FLAGS", &tmp_path)
        .env_remove("LLMUTILS_MODEL")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(overridden.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&overridden.stderr).contains("\"model\":\"override-model\""));
}

#[test]
fn errors_on_missing_model_or_not_found() {
    let no_arg = Command::new(env!("CARGO_BIN_EXE_lflags")).stdin(Stdio::null()).output().unwrap();
    assert_eq!(no_arg.status.code(), Some(2));

    let mut lf = Command::new(env!("CARGO_BIN_EXE_lflags"))
        .arg("nonexistent-model")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    lf.stdin.take().unwrap().write_all(read_fixture("models/openai.json").as_bytes()).unwrap();
    assert_eq!(lf.wait_with_output().unwrap().status.code(), Some(1));
}
