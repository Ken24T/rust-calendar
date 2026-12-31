use std::process::Command;

fn output(mut command: Command) -> Option<String> {
    let result = command.output().ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn git(args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command.args(args);
    output(command)
}

fn revision() -> Option<String> {
    // Resolve paths through Git so linked worktrees and detached CI builds work too.
    let commit = git(&["rev-parse", "--short=12", "HEAD"])?;
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "index", "packed-refs"]
        .into_iter()
        .chain(branch.as_deref())
    {
        if let Some(path) = git(&["rev-parse", "--git-path", name]) {
            if std::path::Path::new(&path).is_file() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    let changes = git(&[
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--",
        "src",
        "assets",
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "manifest.rc",
    ])?;
    Some(if changes.is_empty() {
        commit
    } else {
        format!("{commit}-modified")
    })
}

fn main() {
    for path in [
        "build.rs",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "assets",
        "manifest.rc",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let revision = revision().unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=CALENDAR_REVISION={revision}");
    let mut compiler = Command::new(std::env::var_os("RUSTC").unwrap());
    compiler.arg("--version");
    let version = output(compiler).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=CALENDAR_RUSTC={version}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let parts = [
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
            "0",
        ];
        let header = format!(
            "#define CALENDAR_VERSION {}\n#define CALENDAR_VERSION_TEXT \"{}\"\n",
            parts.join(","),
            parts.join(".")
        );
        std::fs::write(out.join("calendar-version.h"), header)
            .expect("Write Windows version header");
        embed_resource::compile("manifest.rc", embed_resource::NONE);
    }
}
