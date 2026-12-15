mod options;
mod run;
mod scan;

use std::process;

fn main() {
    let options = options::parse_options();
    let binary = scan::executable_path(&options.metallum_path);
    let targets = scan::targets_for(&options);
    if targets.is_empty() {
        options::fail("no artist folders found");
    }
    let mut total = run::ImageStats::default();
    for target in &targets {
        let stats = run::process_target(&binary, target, &options);
        total.saved += stats.saved;
        total.existing += stats.existing;
        total.unavailable += stats.unavailable;
        total.failed += stats.failed;
        total.skipped += stats.skipped;
    }
    println!(
        "Summary: artists={} saved={} existing={} unavailable={} skipped={} failed={}",
        targets.len(),
        total.saved,
        total.existing,
        total.unavailable,
        total.skipped,
        total.failed
    );
    if total.failed > 0 {
        process::exit(1);
    }
}
