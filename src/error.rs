//! Application error types bridged cleanly to `wasm_bindgen::JsValue`.

use std::fmt;

#[derive(Debug)]
pub enum AppError {
    Graphics(String),
    Dom(String),
    Config(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Graphics(msg) => write!(f, "WebGPU graphics error: {msg}"),
            AppError::Dom(msg) => write!(f, "DOM error: {msg}"),
            AppError::Config(msg) => write!(f, "Configuration error: {msg}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<AppError> for wasm_bindgen::JsValue {
    fn from(err: AppError) -> Self {
        wasm_bindgen::JsValue::from_str(&err.to_string())
    }
}
