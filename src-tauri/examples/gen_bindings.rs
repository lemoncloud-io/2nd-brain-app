//! `pnpm gen:bindings` — src/shared/ipc/bindings.ts 를 다시 만든다. ui-hangul-ignore: 주석

fn main() {
    let path = doki_lib::bindings_path();
    if let Err(err) = doki_lib::export_bindings(&path) {
        eprintln!("failed to export bindings to {}: {err}", path.display());
        std::process::exit(1);
    }
    println!("wrote {}", path.display());
}
