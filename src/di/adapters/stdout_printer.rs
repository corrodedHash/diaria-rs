use crate::util::stdout_printer::UserOutput;

pub(in crate::di) struct RealUserOutput;

impl UserOutput for RealUserOutput {
    #[allow(
        clippy::print_stdout,
        reason = "user output adapter is the single production stdout boundary"
    )]
    fn print(&self, text: &str) {
        println!("{text}");
    }

    #[allow(
        clippy::print_stderr,
        reason = "user output adapter is the single production stderr warning boundary"
    )]
    fn warn(&self, text: &str) {
        eprintln!("warning: {text}");
    }
}
