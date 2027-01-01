#![forbid(unsafe_code)]
fn main() {
    let prog = std::env::args()
        .next()
        .and_then(|a| {
            std::path::Path::new(&a)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "mergechanges".to_string());
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(sigmaos_mergechanges::run(&args, &prog));
}
