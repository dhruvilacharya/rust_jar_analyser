use crate::ClassDependencyResult;
use serde_json;
use std::io;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server, StatusCode};

const INDEX_HTML: &str = include_str!("../gui/index.html");
const APP_JS: &str = include_str!("../gui/app.js");
const APP_CSS: &str = include_str!("../gui/style.css");

pub fn run_audit_server(result: ClassDependencyResult, port: u16, open_browser: bool) -> io::Result<()> {
    let graph_json =
        serde_json::to_string(&result).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    let graph_json = Arc::new(graph_json);

    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    let url = format!("http://{addr}/");

    if open_browser {
        let open_url = url.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            let _ = webbrowser::open(&open_url);
        });
    }

    println!("Dependency auditor running at {url}");
    println!("Press Ctrl+C to stop.");

    for request in server.incoming_requests() {
        let graph_json = Arc::clone(&graph_json);
        thread::spawn(move || handle_request(request, &graph_json));
    }

    Ok(())
}

fn handle_request(request: tiny_http::Request, graph_json: &str) {
    let path = request.url().split('?').next().unwrap_or("/");
    let response = match (request.method(), path) {
        (&Method::Get, "/") => html_response(INDEX_HTML),
        (&Method::Get, "/app.js") => js_response(APP_JS),
        (&Method::Get, "/style.css") => css_response(APP_CSS),
        (&Method::Get, "/api/graph") => json_response(graph_json),
        _ => Response::from_string("Not Found")
            .with_status_code(StatusCode(404))
            .with_header(content_type("text/plain; charset=utf-8")),
    };

    let _ = request.respond(response);
}

fn html_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_header(content_type("text/html; charset=utf-8"))
}

fn js_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_header(content_type("application/javascript; charset=utf-8"))
}

fn css_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_header(content_type("text/css; charset=utf-8"))
}

fn json_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_header(content_type("application/json; charset=utf-8"))
}

fn content_type(value: &str) -> Header {
    Header::from_bytes(b"Content-Type", value.as_bytes()).expect("valid content type header")
}
