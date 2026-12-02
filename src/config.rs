use laravel::config::Section;

/// The bar's configuration, read from the `DEBUGBAR_*` environment variables.
#[derive(Debug, Clone, Section)]
pub struct DebugbarConfig {
    /// Follows `APP_DEBUG` when unset.
    #[env("DEBUGBAR_ENABLED")]
    pub enabled: Option<bool>,
    /// How many recent entries are kept.
    #[env("DEBUGBAR_MAX_REQUESTS", default = 50)]
    pub max_requests: usize,
    /// Where entries are kept on disk, relative to the storage directory. `memory` keeps them in
    /// memory only, which is also what tests do when this is unset.
    #[env("DEBUGBAR_STORAGE")]
    pub storage: Option<String>,
    /// The editor that file links open: `vscode`, `cursor`, `zed`, `windsurf`, `sublime`, `idea`,
    /// or a URL with `{file}` and `{line}` placeholders.
    #[env("DEBUGBAR_EDITOR", default = "vscode")]
    pub editor: String,
    /// The project's directory on the machine the editor runs on, when it differs from the
    /// directory the application runs in, such as inside a container.
    #[env("DEBUGBAR_LOCAL_PATH")]
    pub local_path: Option<String>,
    /// Other hosts the bar's records may be read under, separated by commas, such as
    /// `shop.test`. `localhost`, IP addresses, and the host of `APP_URL` always may.
    #[env("DEBUGBAR_HOSTS")]
    pub hosts: Option<String>,
    /// How long a query may take before the bar reports it as slow.
    #[env("DEBUGBAR_SLOW_QUERY_MS", default = 100)]
    pub slow_query_ms: u64,
    /// How long code may hold its thread without yielding before the bar reports it as blocking.
    #[env("DEBUGBAR_BLOCKING_MS", default = 50)]
    pub blocking_ms: u64,
}
