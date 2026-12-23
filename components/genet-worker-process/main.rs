use genet_wasm::RuntimeKind;
use script_runtime_api::{WorkerBackend, run_worker_process};

fn main() {
    let engine = std::thread::Builder::new()
        .name("genet-worker".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(run)
        .expect("start worker engine thread");
    if engine.join().is_err() {
        std::process::exit(101);
    }
}

fn run() {
    if let Err(error) = work(std::env::args().skip(1)) {
        eprintln!("worker helper: {error}");
        std::process::exit(1);
    }
}

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
}

fn work(mut args: impl Iterator<Item = String>) -> std::io::Result<()> {
    let mut engine = None;
    while let Some(option) = args.next() {
        let value = args.next();
        match option.as_str() {
            "--engine" => engine = value,
            "--wasm-runtime" => {
                let kind = value.as_deref().and_then(RuntimeKind::from_name);
                let kind = kind.ok_or_else(|| invalid("no such WebAssembly runtime here"))?;
                genet_wasm::set_default_runtime(kind).map_err(|error| invalid(&error))?;
            },
            _ => return Err(invalid("expected --engine or --wasm-runtime")),
        }
    }
    match engine.as_deref() {
        Some("boa") => run_worker_process::<script_engine_boa::BoaEngine>(WorkerBackend::Boa),
        #[cfg(target_pointer_width = "64")]
        Some("nova") => run_worker_process::<script_engine_nova::NovaEngine>(WorkerBackend::Nova),
        _ => Err(invalid("expected --engine boa|nova")),
    }
}
