//! The text `nomi test` prints: a line for each test, the block under a
//! failed one, and the `test result:` line, as the Go runtime (rt) writes
//! them.
//!
//! Plain data goes in and text comes out. The crate holds no Nomi value: an
//! operand, a row or a returned value arrives as the text it reads as, which
//! is where rt draws the line too (rt/assertion.go). So the caller renders
//! each value, and this crate decides which reason a failure gives, which
//! rows are worth showing, and the layout.
//!
//! * [`Site`] judges an assertion and builds its [`AssertionFailure`]
//!   (rt/assertion.go, rt/assertable.go).
//! * [`Reporter`] writes and counts the outcomes (rt/testreport.go).
//! * [`format_assertion_failure`] is the report as `AssertionFailure.format`
//!   answers it.
//!
//! Whether to color is the caller's to decide. Source inside a colored
//! report is highlighted by what the caller gives for it
//! ([`Reporter::highlighting`]), since that takes the lexer.

mod failure;
mod layout;
mod report;

pub use failure::{
    function_row_text, record_operand, subtest_name_trap_failure, subtests_failure,
    AssertableDetails, AssertionFailure, Binding, Detail, Diff, EarlyReturnFailure, Failure,
    Keyword, Observed, Site, Stage, SubtestFailure,
};
pub use nomi_text::diff::replay_header;
pub use nomi_text::literal::unquote_string_literal;

pub use layout::{
    dbg_text, format_assertion_failure, format_early_return_failure, write_assertion_failure,
    Highlight, Looks,
};
pub use report::{case_label, ok_line, Blocked, Case, CaseCount, Counts, LoadFailure, Reporter};
