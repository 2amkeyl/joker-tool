pub fn build_version() -> String {
    option_env!("YTM_VERSION")
        .filter(|v| !v.is_empty())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
        .to_owned()
}
