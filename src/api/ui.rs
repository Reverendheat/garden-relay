use axum::response::Html;

pub async fn admin_ui() -> Html<&'static str> {
    Html(ADMIN_UI)
}

const ADMIN_UI: &str = include_str!("admin.html");

#[cfg(test)]
mod tests {
    use super::ADMIN_UI;

    #[test]
    fn admin_ui_includes_policy_playground() {
        assert!(ADMIN_UI.contains("data-view=\"playground\""));
        assert!(ADMIN_UI.contains("id=\"playground-policy\""));
        assert!(ADMIN_UI.contains("id=\"playground-request\""));
        assert!(ADMIN_UI.contains("/v1/playground/evaluate"));
        assert!(ADMIN_UI.contains("id=\"login-screen\""));
        assert!(ADMIN_UI.contains("data-view=\"tenants\""));
        assert!(ADMIN_UI.contains("id=\"created-key\""));
        assert!(ADMIN_UI.contains("/v1/admin/login"));
    }
}
