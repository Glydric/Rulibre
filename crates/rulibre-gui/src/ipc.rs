use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_wasm_bindgen::{from_value, to_value};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::*;

use crate::types::{Book, Config, ConvertOk, Device, DeviceEvent, Metadata};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "core"])]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], js_name = "convertFileSrc")]
    fn convert_file_src(path: &str, protocol: &str) -> String;

    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "event"], js_name = "listen")]
    async fn listen_event(event: &str, handler: &js_sys::Function) -> Result<JsValue, JsValue>;
}

/// Invokes a Tauri command. A rejected promise (a command returning `Err`)
/// becomes `Err` with the command's error message.
async fn call<R: DeserializeOwned>(cmd: &str, args: impl Serialize) -> Result<R, String> {
    let args = to_value(&args).map_err(|e| e.to_string())?;
    let value = invoke(cmd, args).await.map_err(js_error)?;
    from_value(value).map_err(|e| e.to_string())
}

fn js_error(err: JsValue) -> String {
    err.as_string().unwrap_or_else(|| format!("{err:?}"))
}

#[derive(Serialize)]
struct Empty {}

#[derive(Serialize)]
struct PathArg {
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BookPathArg {
    book_path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryPathArg {
    library_path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TargetFormatsArgs {
    formats: String,
    has_kepubify: bool,
    has_calibre_convert: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportArgs {
    library_path: String,
    paths: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConvertArgs {
    book_path: String,
    target: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SendArgs {
    book_path: String,
    author: String,
}

pub async fn load_config() -> Result<Option<Config>, String> {
    call("load_config", Empty {}).await
}

pub async fn save_config(library_path: String) -> Result<(), String> {
    call("save_config", LibraryPathArg { library_path }).await
}

pub async fn validate_library(path: String) -> Result<String, String> {
    call("validate_library", PathArg { path }).await
}

pub async fn scan_library(path: String) -> Result<Vec<Book>, String> {
    call("scan_library", PathArg { path }).await
}

pub async fn parse_metadata(book_path: String) -> Result<Option<Metadata>, String> {
    call("parse_metadata", BookPathArg { book_path }).await
}

pub async fn available_backends() -> Result<(bool, bool), String> {
    call("available_backends", Empty {}).await
}

pub async fn target_formats(
    formats: String,
    has_kepubify: bool,
    has_calibre_convert: bool,
) -> Result<Vec<(String, String)>, String> {
    let args = TargetFormatsArgs {
        formats,
        has_kepubify,
        has_calibre_convert,
    };
    call("target_formats", args).await
}

pub async fn convert_book(book_path: String, target: String) -> Result<ConvertOk, String> {
    call("convert_book", ConvertArgs { book_path, target }).await
}

pub async fn send_to_device(book_path: String, author: String) -> Result<String, String> {
    call("send_to_device", SendArgs { book_path, author }).await
}

/// Drops book files onto the library. Rulibre writes the library itself, so
/// this needs no Calibre installation.
pub async fn import_books(
    library_path: String,
    paths: Vec<String>,
) -> Result<crate::types::ImportOutcome, String> {
    call(
        "import_books",
        ImportArgs {
            library_path,
            paths,
        },
    )
    .await
}

/// Creates an empty library so Rulibre can be used without Calibre.
pub async fn create_library(path: String) -> Result<String, String> {
    call("create_library", PathArg { path }).await
}

/// Whether a folder can become a new library (it is empty or does not exist).
pub async fn can_create_library(path: String) -> Result<bool, String> {
    call("can_create_library", PathArg { path }).await
}

pub async fn current_device() -> Result<Option<Device>, String> {
    call("current_device", Empty {}).await
}

/// URL of a book's `cover.jpg`, served by the backend's `cover://` protocol.
pub fn cover_url(book_path: &str) -> String {
    convert_file_src(book_path, "cover")
}

#[derive(serde::Deserialize)]
struct EventPayload<T> {
    payload: T,
}

/// Subscribes to a Tauri event for the lifetime of the window. The closure is
/// leaked into JS on purpose: listeners live as long as the app does.
pub fn listen<T, F>(event: &'static str, mut on_event: F)
where
    T: DeserializeOwned + 'static,
    F: FnMut(T) + 'static,
{
    let closure = Closure::<dyn FnMut(JsValue)>::new(move |js: JsValue| {
        if let Ok(EventPayload { payload }) = from_value::<EventPayload<T>>(js) {
            on_event(payload);
        }
    });
    let function = closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
    closure.forget();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = listen_event(event, &function).await {
            web_sys::console::error_1(&err);
        }
    });
}

pub fn listen_device_events(on_event: impl FnMut(DeviceEvent) + 'static) {
    listen("device-event", on_event);
}

#[derive(serde::Deserialize)]
pub struct DragDropPayload {
    #[serde(default)]
    pub paths: Vec<String>,
}
