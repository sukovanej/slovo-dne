use super::*;

fn env<'a>(vars: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

#[test]
fn exports_only_with_an_endpoint() {
    assert!(!exporting(env(&[])));
    assert!(!exporting(env(&[("OTEL_EXPORTER_OTLP_ENDPOINT", " ")])));
    assert!(exporting(env(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://localhost:4318")])));
    assert!(exporting(env(&[("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://localhost:4318/v1/traces")])));
    let off = [("OTEL_EXPORTER_OTLP_ENDPOINT", "http://localhost:4318"), ("OTEL_SDK_DISABLED", "TRUE")];
    assert!(!exporting(env(&off)));
}

#[test]
fn keeps_a_service_name_set_in_the_environment() {
    assert!(!names_service(env(&[])));
    assert!(names_service(env(&[("OTEL_SERVICE_NAME", "slovo")])));
    assert!(names_service(env(&[("OTEL_RESOURCE_ATTRIBUTES", "deployment.environment=prod, service.name=slovo")])));
    assert!(!names_service(env(&[("OTEL_RESOURCE_ATTRIBUTES", "service.namespace=home")])));
}
