/// Size limits of one page. The server reads its own values from the
/// environment; these are the starting ones, which the app can check before
/// asking. Quotas per key and for the whole service are server-side only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_html_bytes: u64,
    pub max_asset_bytes: u64,
    pub max_assets: usize,
    pub max_page_bytes: u64,
}

const MIB: u64 = 1024 * 1024;

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_html_bytes: 2 * MIB,
            max_asset_bytes: 10 * MIB,
            max_assets: 100,
            max_page_bytes: 50 * MIB,
        }
    }
}
