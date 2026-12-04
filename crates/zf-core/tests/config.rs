use zf_core::{Config, ProviderConfig, ProviderKind};

#[test]
fn duplicate_provider_ids_are_rejected() {
    let config = Config {
        providers: vec![
            ProviderConfig {
                id: "same".into(),
                kind: ProviderKind::OpenAi,
                base_url: "https://example.test/v1".into(),
                model: "model".into(),
                ..ProviderConfig::default()
            },
            ProviderConfig {
                id: "same".into(),
                kind: ProviderKind::Anthropic,
                base_url: "https://example.test".into(),
                model: "model".into(),
                ..ProviderConfig::default()
            },
        ],
        ..Config::default()
    };
    assert!(config.validate().is_err());
}

#[test]
fn insecure_remote_http_is_rejected() {
    let config = Config {
        providers: vec![ProviderConfig {
            id: "remote".into(),
            kind: ProviderKind::OpenAi,
            base_url: "http://example.test/v1".into(),
            model: "model".into(),
            ..ProviderConfig::default()
        }],
        ..Config::default()
    };
    assert!(config.validate().is_err());
}
