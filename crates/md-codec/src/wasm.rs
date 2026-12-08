// JS-facing API for a wasm32-unknown-unknown build: JSON strings in and out.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn parse(markdown: &str) -> String {
    crate::parse_to_json(markdown)
}

#[wasm_bindgen]
pub fn serialize(json: &str) -> Result<String, JsError> {
    crate::serialize_json(json).map_err(|error| JsError::new(&error.to_string()))
}
