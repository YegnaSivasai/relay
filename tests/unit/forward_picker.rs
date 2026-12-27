use super::parse_resources;

#[test]
fn discovery_returns_sorted_unique_resource_names() {
    let response = br#"{"items":[
        {"metadata":{"name":"service-b"}},
        {"metadata":{"name":"service-a"}},
        {"metadata":{"name":"service-a"}},
        {"metadata":{"name":"--invalid"}},
        {"metadata":{}}
    ]}"#;
    let resources = parse_resources(response).unwrap();
    assert!(
        resources
            .iter()
            .map(|resource| resource.name.as_str())
            .eq(["service-a", "service-b"])
    );
    assert!(parse_resources(br#"{"kind":"Status"}"#).is_err());
}

#[test]
fn service_ports_use_tcp_service_ports_in_declared_order() {
    let response = br#"{"items":[{"metadata":{"name":"api"},"spec":{"ports":[
        {"port":443,"targetPort":"https","protocol":"TCP"},
        {"port":80,"targetPort":8080},
        {"port":53,"protocol":"UDP"},
        {"port":5000,"protocol":"SCTP"},
        {"port":443},
        {"port":0},
        {"port":65536}
    ]}}]}"#;
    assert_eq!(parse_resources(response).unwrap()[0].ports, [443, 80]);
}

#[test]
fn forward_picker_reuses_resources_only_for_the_current_scope() {
    use super::{Choices, Scope};
    let scope = Scope {
        executable: "kubectl".into(),
        kubeconfig: Some("fixture".into()),
        context: "dev".into(),
        namespace: Some("apps".into()),
    };
    let resources = parse_resources(
        br#"{"items":[{"metadata":{"name":"web"},"spec":{"ports":[{"port":8080}]}}]}"#,
    )
    .unwrap();
    let original = resources.as_ptr();
    let choices = Choices {
        scope: Some(scope.clone()),
        result: Some(Ok(resources)),
        ..Default::default()
    };
    let current = choices.resources(Some(&scope)).unwrap();
    assert_eq!(current.as_ptr(), original);
    assert_eq!(current[0].ports, [8080]);
    assert!(choices.resources(None).is_err());
    for other in [
        Scope {
            context: "prod".into(),
            ..scope.clone()
        },
        Scope {
            namespace: Some("other".into()),
            ..scope.clone()
        },
        Scope {
            kubeconfig: None,
            ..scope.clone()
        },
        Scope {
            executable: "other".into(),
            ..scope.clone()
        },
    ] {
        assert!(choices.resources(Some(&other)).is_err());
    }
}

#[test]
fn forward_picker_distinguishes_loading_errors_and_empty_results() {
    let scope = super::Scope {
        executable: "kubectl".into(),
        kubeconfig: None,
        context: "dev".into(),
        namespace: None,
    };
    let mut choices = super::Choices::default();
    assert!(choices.resources(None).is_err());
    choices.scope = Some(scope.clone());
    assert_eq!(
        choices.resources(Some(&scope)).err().as_deref(),
        Some("Loading…")
    );
    choices.result = Some(Err(anyhow::anyhow!("fixture error")));
    assert_eq!(
        choices.resources(Some(&scope)).err().as_deref(),
        Some("fixture error")
    );
    choices.result = Some(Ok(Vec::new()));
    assert!(choices.resources(Some(&scope)).unwrap().is_empty());
}
