use std::path::PathBuf;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::middleware::PreventRequestForgery;

use crate::config::DebugbarConfig;
use crate::insights::Limits;
use crate::layer::Collect;
use crate::middleware::{inspect_request, record_request};
use crate::store::Store;
use crate::{mcp, requests};

/// Registers the bar: its `tracing` layer, middleware, routes, and assets.
///
/// It registers nothing unless `DEBUGBAR_ENABLED` is on, which follows `APP_DEBUG` when unset.
///
/// ```no_run
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(debugbar::DebugbarServiceProvider);
/// });
/// ```
pub struct DebugbarServiceProvider;

impl ServiceProvider for DebugbarServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        if !is_enabled(app.config()) {
            return;
        }

        let store = store_of(app.config());

        app.instance(store.clone());
        app.logging().layer(Collect { store });
        app.errors().report_all(crate::messages::record_error);
        app.routing().assets("debugbar", laravel::embed!("public"));

        app.routing().web(|route| {
            route.middleware(crate::access::local).group(|route| {
                route.get("/_debugbar/requests", requests::index);
                route.get("/_debugbar/requests/{id}", requests::show);
                route
                    .post("/_debugbar/mcp", mcp::store)
                    .without_middleware::<PreventRequestForgery>();
            });
        });

        app.middleware()
            .web(|web| {
                web.prepend(record_request).append(inspect_request);
            })
            .api(|api| {
                api.prepend(record_request).append(inspect_request);
            });
    }

    #[cfg(feature = "database")]
    async fn boot(&self, app: &laravel::container::Container) -> laravel::Result<()> {
        if is_enabled(app.config()) {
            laravel::db::listen(crate::collector::record_query);
        }

        Ok(())
    }
}

fn is_enabled(config: &Config) -> bool {
    config.section::<DebugbarConfig>().enabled.unwrap_or(config.app.debug)
}

fn store_of(config: &Config) -> Store {
    let debugbar = config.section::<DebugbarConfig>();
    let limits = Limits {
        slow_query_ms: debugbar.slow_query_ms as f64,
        blocking_ms: debugbar.blocking_ms as f64,
    };

    Store::new(debugbar.max_requests, limits, directory_of(config, debugbar))
}

/// Where entries are kept on disk. Tests keep them in memory unless they name a directory.
fn directory_of(config: &Config, debugbar: &DebugbarConfig) -> Option<PathBuf> {
    match debugbar.storage.as_deref() {
        Some("memory") => None,
        Some(directory) => Some(config.app.storage_path(directory)),
        None if config.app.env.as_str() == "testing" => None,
        None => Some(config.app.storage_path("debugbar")),
    }
}
