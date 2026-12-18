use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let out = Command::new("node")
        .args(["../../scripts/version.mjs", "--write", "--cargo"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    print!(
        "{}",
        String::from_utf8(out.stdout)
            .unwrap()
            .replace("changed=../", "changed=../../")
    );

    println!("cargo:rerun-if-changed=../../assets/app/png/popper-app-256x256.png");
    println!("cargo:rerun-if-changed=../../assets/app/ico/popper-app.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon();
    }
}

fn embed_windows_icon() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("missing OUT_DIR"));
    let rc = out.join("popper.rc");
    let res = out.join("popper.res");
    let icon =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/app/ico/popper-app.ico");
    let icon = icon
        .to_str()
        .expect("non-Unicode icon path")
        .replace('\\', "/");
    fs::write(&rc, format!("1 ICON \"{icon}\"\n")).expect("failed to write popper.rc");

    let mut errors = String::new();
    for tool in ["llvm-rc", "rc.exe", "llvm-windres"] {
        let mut command = Command::new(tool);
        match tool {
            "llvm-windres" => command.arg(&rc).args(["-O", "res", "-o"]).arg(&res),
            _ => command
                .arg(if tool == "llvm-rc" { "/FO" } else { "/fo" })
                .arg(&res)
                .arg(&rc),
        };
        match command.output() {
            Ok(output) if output.status.success() && res.is_file() => {
                println!("cargo:rustc-link-arg-bin=popper={}", res.display());
                return;
            }
            Ok(output) => errors.push_str(&format!(
                "{tool} ({}): {}{}\n",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )),
            Err(error) => errors.push_str(&format!("{tool}: {error}\n")),
        }
    }
    panic!("failed to compile {icon} into popper.res:\n{errors}");
}
