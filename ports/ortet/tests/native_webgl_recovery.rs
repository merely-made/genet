// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

fn main() {
    // AppKit requires a process main thread for each native event loop.
    // Run both supported engines in their own process, with separate captures.
    let args: Vec<_> = std::env::args().skip(1).collect();
    let engines = [
        "bole",
        #[cfg(all(feature = "scripted-nova", target_pointer_width = "64"))]
        "vano",
    ];
    if let Some(engine) = args.iter().find_map(|arg| arg.strip_prefix("--engine=")) {
        assert!(engines.contains(&engine));
        #[cfg(not(target_arch = "wasm32"))]
        ortet::shell::native_webgl_recovery_fixture(engine);
        return;
    }
    let run = args
        .iter()
        .any(|arg| arg == "--ignored" || arg == "--include-ignored");
    for engine in engines {
        let name = format!("native_webgl_recovery_{engine}");
        if !args
            .iter()
            .filter(|arg| !arg.starts_with('-'))
            .all(|filter| name.contains(filter))
        {
            continue;
        }
        if args.iter().any(|arg| arg == "--list") {
            println!("{name}: test");
        } else if run {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.arg(format!("--engine={engine}"));
            if let Some(dir) = std::env::var_os("ORTET_TARGET_EVIDENCE") {
                child.env(
                    "ORTET_TARGET_EVIDENCE",
                    std::path::PathBuf::from(dir).join(engine),
                );
            }
            assert!(child.status().unwrap().success(), "{name}");
            println!("{name} ... ok");
        } else {
            println!("{name} ... ignored, requires an actual native window and GPU");
        }
    }
}
