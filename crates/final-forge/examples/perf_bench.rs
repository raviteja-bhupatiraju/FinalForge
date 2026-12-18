//! Performance benchmarks for large projects (see `final_forge::perf::bench`).
//! Build it optimized and run it on the build server:
//!
//! `perf_bench --scratch ~/scratch/perf [--sections walk,quick,find,watch,editor,lsp,ide,git,soak]
//!  [--files 20000] [--lines 110] [--real PATH]... [--soak-secs 60] [--json out.json] [--keep] [--reuse]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match final_forge::perf::bench::Opts::parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("perf_bench: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = final_forge::perf::bench::run(&opts) {
        eprintln!("perf_bench: {e}");
        std::process::exit(1);
    }
}
