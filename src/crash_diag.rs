//! Diagnostic crash hook for smoke runs. Isolated outside `src/studio/`
//! so platform exception codes stay outside UI token boundary checks.

pub fn install_if_smoke() {}
