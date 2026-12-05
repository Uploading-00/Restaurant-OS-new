//! Deployment mode (ROS-SEC-001). Development permits the convenience
//! defaults; Production refuses to start without an explicit, secure setup.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    /// Default follows the build profile, so a release binary is Production
    /// unless `ROS_ENV` says otherwise — never silently production-unaware.
    pub fn parse(raw: Option<&str>) -> Result<Environment, String> {
        match raw.map(|v| v.trim().to_ascii_lowercase()) {
            None => Ok(if cfg!(debug_assertions) {
                Environment::Development
            } else {
                Environment::Production
            }),
            Some(v) if v == "development" || v == "dev" => Ok(Environment::Development),
            Some(v) if v == "production" || v == "prod" => Ok(Environment::Production),
            Some(other) => Err(format!(
                "ROS_ENV غير صالح: '{other}' — القيم المسموحة development أو production"
            )),
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Environment::Production)
    }
}
