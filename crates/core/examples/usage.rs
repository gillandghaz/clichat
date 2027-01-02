//! Prints current plan usage. Runs locally in the CLI: no tokens are used.
fn main() {
    match clichat_core::usage::fetch() {
        Ok(u) => {
            for w in u.windows {
                println!("{:<8} {:>5.1}%  resets {}", w.label, w.percent, w.resets);
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
