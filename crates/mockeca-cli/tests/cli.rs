use std::process::{Command, Output};

fn mockeca(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mockeca"))
        .args(args)
        .output()
        .expect("run mockeca")
}

#[test]
fn prints_the_engine_version() {
    let output = mockeca(&["--version"]);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("mockeca {}\n", mockeca_core::version())
    );
}

#[test]
fn bad_usage_exits_with_two() {
    assert_eq!(mockeca(&["--nope"]).status.code(), Some(2));
    assert_eq!(mockeca(&[]).status.code(), Some(2));
}
