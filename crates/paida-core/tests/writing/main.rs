//! Loopback integration regression tests for one-shot text-node generation
//! (`Session::plan_text`, `Session::generate_text`, `text_generation_status`).
//! Uses isolated temporary projects, in-memory loopback catalogues with no
//! credentials or env mutations, and deterministic gates to avoid flaky waits.
mod contrast;
mod flow;
mod safety;
mod support;
