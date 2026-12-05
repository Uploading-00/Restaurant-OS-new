//! Request/response bodies for the authentication routes.

use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct LoginBody {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
    /// Kind of client asking to log in; only used for first-run bootstrap.
    #[serde(default)]
    pub app_type: Option<String>,
}

#[derive(Deserialize)]
pub struct PinLoginBody {
    pub username: String,
    pub pin: String,
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
    #[serde(default)]
    pub app_type: Option<String>,
}

#[derive(Deserialize)]
pub struct RefreshBody {
    pub refresh_token: String,
}

#[derive(Deserialize)]
pub struct DeviceGate {
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
}

#[derive(Deserialize)]
pub struct ChangePasswordBody {
    pub current_password: String,
    pub new_password: String,
}
