//! The server load bench's program: read the command line, do the run, say how it went.
//!
//! ```text
//! cargo run --profile play --target-dir target/agent -p sa_loadtest -- paced --players 20 --workers 4
//! cargo run --profile play --target-dir target/agent -p sa_loadtest -- help
//! ```
//!
//! Exit code 0 = it ran (slow numbers are a result, not a failure); 1 = planets ended differently on different numbers
//! of threads; 2 = the command line was wrong.

use sa_loadtest::{counting::Counting, flags, runs};
use std::process::ExitCode;

/// Passes everything on to the system's allocator; the `memory` run switches its counting on.
#[global_allocator]
static MEMORY: Counting = Counting;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match flags::parse(&args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            print!("{}", flags::help());
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n(`sa_loadtest help` lists every option)");
            return ExitCode::from(2);
        }
    };
    if runs::run_all(options, &format!("sa_loadtest {}", args.join(" "))) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
