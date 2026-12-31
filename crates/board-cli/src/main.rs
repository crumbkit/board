//! The `board` binary: installs the global allocator and delegates to
//! `board_cli::main`.

#[cfg(test)]
mod tests;

use std::process::ExitCode;

/// A snapshot allocates and frees a value for each row of the working tree,
/// about 50,000 a run, and mimalloc does that faster than the system
/// allocator.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    board_cli::main()
}
