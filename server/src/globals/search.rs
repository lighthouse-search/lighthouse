// Search backend client.
//
// Lighthouse runs against either Elasticsearch or OpenSearch. The two speak
// the same REST API for the operations we use (search, bulk, delete_by_query).
// We use the `opensearch` crate (a fork of `elasticsearch-rs`) because it
// sends plain `application/json` headers, which both servers accept — whereas
// the v8 `elasticsearch` crate sends `compatible-with=8` headers that
// OpenSearch 2.x rejects with HTTP 406.
//
// The backend and its credentials come from the config, in a section named
// after it (the backend is only logged; the wire protocol is the same):
//
//   [elasticsearch]                     # or [opensearch]
//   host = "https://127.0.0.1:9200"
//   username = "elastic"
//   password_env = "search_password"    # the environment variable holding the password
//   ca_cert_path = "/path/to/ca.pem"    # optional

use once_cell::sync::Lazy;
use opensearch::{
    auth::Credentials,
    cert::{Certificate, CertificateValidation},
    http::transport::{SingleNodeConnectionPool, TransportBuilder},
    OpenSearch,
};
use url::Url;

use crate::globals::environment_variables;
use crate::structs::ConfigSearch;
use crate::CONFIG_VALUE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchBackend {
    Elasticsearch,
    OpenSearch,
}

// The configured backend and its section. Exactly one of [elasticsearch] and [opensearch] has to be there.
fn search_config() -> (SearchBackend, ConfigSearch) {
    match (CONFIG_VALUE.elasticsearch.clone(), CONFIG_VALUE.opensearch.clone()) {
        (Some(config), None) => (SearchBackend::Elasticsearch, config),
        (None, Some(config)) => (SearchBackend::OpenSearch, config),
        (Some(_), Some(_)) => panic!("The config has both [elasticsearch] and [opensearch]; keep the one you use."),
        (None, None) => panic!(
            "The config needs an [elasticsearch] or [opensearch] section (host, username, password_env). \
             The search_* / elastic_* environment variables are no longer read."
        ),
    }
}

fn section(backend: SearchBackend) -> &'static str {
    match backend {
        SearchBackend::Elasticsearch => "elasticsearch",
        SearchBackend::OpenSearch => "opensearch",
    }
}

pub static CLIENT: Lazy<OpenSearch> = Lazy::new(|| client(None));

/// A client for the configured backend signed in as another user than the config's, e.g. an admin for
/// `lighthouse indices create`.
pub fn client_as(username: String, password: String) -> OpenSearch {
    client(Some(Credentials::Basic(username, password)))
}

fn client(credentials: Option<Credentials>) -> OpenSearch {
    let (backend, config) = search_config();
    let name = section(backend);
    log::info!("Search backend: {:?}", backend);

    let credentials = credentials.unwrap_or_else(|| {
        let password_env = config.password_env.unwrap_or_else(|| panic!("config.{}.password_env is missing.", name));
        let password = environment_variables::get(&password_env)
            .unwrap_or_else(|| panic!("The environment variable named by config.{}.password_env ('{}') is missing.", name, password_env));
        let username = config.username.unwrap_or_else(|| panic!("config.{}.username is missing.", name));
        Credentials::Basic(username, password)
    });

    let host = config.host.unwrap_or_else(|| panic!("config.{}.host is missing.", name));
    let url = Url::parse(&host).unwrap_or_else(|e| panic!("config.{}.host isn't a URL: {}", name, e));
    let conn_pool = SingleNodeConnectionPool::new(url);

    // TLS validation policy:
    //   --no-index-tls            → skip validation entirely (dev / self-signed
    //                                without a CA on hand). Must be set
    //                                explicitly; we never silently disable.
    //   ca_cert_path = "..."      → pin to a private CA (in-cluster ES/OS
    //                                fronted by cert-manager).
    //   neither                   → validate against the system trust store.
    //                                Required for managed providers like
    //                                DigitalOcean whose endpoints use
    //                                publicly-trusted certs.
    let no_tls = std::env::args().any(|a| a == "--no-index-tls");
    let cert_validation = if no_tls {
        log::warn!("--no-index-tls set: skipping search backend TLS validation");
        CertificateValidation::None
    } else if let Some(path) = config.ca_cert_path {
        let pem = std::fs::read(&path).unwrap_or_else(|e| panic!("Failed to read config.{}.ca_cert_path: {}", name, e));
        let ca = Certificate::from_pem(&pem).expect("Failed to parse CA certificate.");
        CertificateValidation::Full(ca)
    } else {
        CertificateValidation::Default
    };

    let transport = TransportBuilder::new(conn_pool)
        .auth(credentials)
        .cert_validation(cert_validation)
        .build()
        .expect("Failed to build search transport.");

    OpenSearch::new(transport)
}
