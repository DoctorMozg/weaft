//! Standard output and error for the commands. A reader that leaves early, as `| head` does, is not
//! an error; any other write failure panics like `println!`.

use std::fmt::Arguments;
use std::io::{ErrorKind, Write, stderr, stdout};

/// `print!` that tolerates a closed pipe.
macro_rules! out {
    ($($arg:tt)*) => { $crate::console::write_out(format_args!($($arg)*)) };
}

/// `println!` that tolerates a closed pipe.
macro_rules! outln {
    () => { $crate::console::out!("\n") };
    ($($arg:tt)*) => { $crate::console::out!("{}\n", format_args!($($arg)*)) };
}

/// `eprintln!` that tolerates a closed pipe.
macro_rules! errln {
    ($($arg:tt)*) => {
        $crate::console::write_err(format_args!("{}\n", format_args!($($arg)*)))
    };
}

pub(crate) use {errln, out, outln};

pub(crate) fn write_out(text: Arguments<'_>) {
    write(stdout(), "stdout", text);
}

pub(crate) fn write_err(text: Arguments<'_>) {
    write(stderr(), "stderr", text);
}

fn write(mut stream: impl Write, name: &str, text: Arguments<'_>) {
    match stream.write_fmt(text) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => {
            panic!("failed printing to {name}: {error}")
        },
        _ => {},
    }
}
