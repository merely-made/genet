use std::path::PathBuf;

fn main() {
    let repo: PathBuf = std::env::var("GENET_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .expect("repository root")
        });
    let web_tests = paredros::Suites::beside(env!("CARGO_MANIFEST_DIR"))
        .and_then(|suites| suites.suite("wpt/tests"))
        .map_err(|error| error.to_string());
    let generated =
        match web_tests.and_then(|suite| genet_idl_interface_table::generate(suite.folder())) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("generate: {e}");
                std::process::exit(2);
            },
        };
    let out = repo.join(genet_idl_interface_table::OUTPUT_PATH);
    if std::env::args().any(|a| a == "--check") {
        let current = std::fs::read_to_string(&out).unwrap_or_default();
        if current.replace("\r\n", "\n") != generated {
            eprintln!("{} is out of date; rerun the generator", out.display());
            std::process::exit(1);
        }
        println!("{} is current", out.display());
        return;
    }
    std::fs::write(&out, generated).expect("write generated table");
    println!("wrote {}", out.display());
}
