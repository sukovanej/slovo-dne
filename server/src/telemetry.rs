//! Logs to stderr and, when an OTLP endpoint is set, traces to an OpenTelemetry collector.
//!
//! Tracing spans become OpenTelemetry spans: one per HTTP request, background job and LLM call.
//! The exporter speaks OTLP over HTTP (protobuf) and reads the standard variables itself:
//! `OTEL_EXPORTER_OTLP_ENDPOINT` (e.g. `http://localhost:4318`), `OTEL_EXPORTER_OTLP_HEADERS`
//! for an API key, `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES` and `OTEL_TRACES_SAMPLER`.

use std::time::Duration;

use axum::{
    extract::MatchedPath,
    http::{Request, Response},
};
use opentelemetry::{global, trace::TracerProvider as _, KeyValue};
use opentelemetry_http::HeaderExtractor;
use opentelemetry_sdk::{propagation::TraceContextPropagator, trace::SdkTracerProvider, Resource};
use tracing::{field::Empty, Span};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Holds the tracer provider, so spans still queued can be sent on shutdown.
pub struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

/// Installs the global subscriber. Without an OTLP endpoint it only logs, as before.
pub fn init() -> anyhow::Result<Telemetry> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "slovo_dne=info,tower_http=info".into());
    let var = |name: &str| std::env::var(name).ok();
    let provider = exporting(var).then(|| provider(var)).transpose()?;
    let otel = provider
        .as_ref()
        .map(|p| tracing_opentelemetry::layer().with_tracer(p.tracer(env!("CARGO_PKG_NAME"))));
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(otel)
        .init();
    if provider.is_some() {
        tracing::info!("exporting traces over OTLP");
    }
    Ok(Telemetry { provider })
}

impl Telemetry {
    /// Sends the spans still waiting in the batch.
    pub async fn shutdown(self) {
        let Some(provider) = self.provider else { return };
        // The exporter's HTTP client blocks, so it must not run on a runtime thread.
        match tokio::task::spawn_blocking(move || provider.shutdown()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("could not flush traces: {e}"),
            Err(e) => tracing::warn!("could not flush traces: {e}"),
        }
    }
}

/// Traces go out when an OTLP endpoint is set and the SDK isn't turned off.
fn exporting(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name| var(name).is_some_and(|v| !v.trim().is_empty());
    let disabled = var("OTEL_SDK_DISABLED").is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    !disabled && (set("OTEL_EXPORTER_OTLP_ENDPOINT") || set("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"))
}

/// The service is "slovo-dne" unless OTEL_SERVICE_NAME or OTEL_RESOURCE_ATTRIBUTES name it.
fn names_service(var: impl Fn(&str) -> Option<String>) -> bool {
    var("OTEL_SERVICE_NAME").is_some_and(|v| !v.trim().is_empty())
        || var("OTEL_RESOURCE_ATTRIBUTES")
            .is_some_and(|v| v.split(',').any(|kv| kv.split('=').next().is_some_and(|k| k.trim() == "service.name")))
}

fn provider(var: impl Fn(&str) -> Option<String>) -> anyhow::Result<SdkTracerProvider> {
    let exporter = opentelemetry_otlp::SpanExporter::builder().with_http().build()?;
    let mut resource =
        Resource::builder().with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")));
    if !names_service(var) {
        resource = resource.with_service_name(env!("CARGO_PKG_NAME"));
    }
    // Continue a trace that a reverse proxy started, through its `traceparent` header.
    global::set_text_map_propagator(TraceContextPropagator::new());
    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource.build())
        .build())
}

/// The span of one HTTP request, named after its route ("GET /api/words/{id}") as the HTTP
/// semantic conventions ask. The query string stays out: the dev login carries an email there.
pub fn http_span<B>(req: &Request<B>) -> Span {
    let method = req.method().as_str();
    let route = req.extensions().get::<MatchedPath>().map(MatchedPath::as_str);
    let name = match route {
        Some(route) => format!("{method} {route}"),
        None => method.to_string(),
    };
    let span = tracing::info_span!(
        "request",
        otel.name = name,
        otel.kind = "server",
        otel.status_code = Empty,
        http.request.method = method,
        http.route = route,
        url.path = req.uri().path(),
        http.response.status_code = Empty,
    );
    let parent = global::get_text_map_propagator(|p| p.extract(&HeaderExtractor(req.headers())));
    // Fails only when no OpenTelemetry layer is installed, and then there is nothing to link.
    let _ = span.set_parent(parent);
    span
}

/// Records the status on the request's span. Only server errors mark it failed.
pub fn record_response<B>(res: &Response<B>, _latency: Duration, span: &Span) {
    let status = res.status();
    span.record("http.response.status_code", status.as_u16());
    if status.is_server_error() {
        span.record("otel.status_code", "error");
    }
}

#[cfg(test)]
#[path = "tests/telemetry.rs"]
mod tests;
