//! Generic-free, object-safe host seam for provider endpoints.
use zeroize::Zeroizing;

/// Host-supplied provider endpoint metadata and lazy credential reader.
/// Secrets are fetched only when `read_secret` is explicitly called by the
/// transport and must never be printed in `Debug`, logs, or errors.
pub trait ProviderEndpoint {
    fn enabled(&self) -> bool;
    fn base_url(&self) -> &str;
    fn auth_header(&self) -> &str;
    fn timeout_seconds(&self) -> u64;
    fn read_secret(&self) -> Result<Option<Zeroizing<String>>, String>;
}
