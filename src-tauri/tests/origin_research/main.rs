//! Opt-in desktop experiment. All pages, origins and response bodies are fixture data.
#![cfg(all(windows, debug_assertions, feature = "poc-interception"))]

mod fixture;

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::mpsc;
use std::time::Duration;
use tauri::utils::config::AppDirectoriesOverride;
use tauri::{WebviewUrl, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR, Result};

fn command(
    core: &ICoreWebView2,
    session: &str,
    method: &'static str,
    params: Value,
    next: impl FnOnce() + 'static,
) -> Result<()> {
    let callback =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
            if let Err(err) = status {
                eprintln!("CDP {method} returned {}", err.code().0);
            }
            next();
            Ok(())
        }));
    let params = HSTRING::from(params.to_string());
    let name = HSTRING::from(method);
    unsafe {
        if session.is_empty() {
            core.CallDevToolsProtocolMethod(&name, &params, &callback)
        } else {
            core.cast::<ICoreWebView2_11>()?
                .CallDevToolsProtocolMethodForSession(
                    &HSTRING::from(session),
                    &name,
                    &params,
                    &callback,
                )
        }
    }
}

fn sequence(
    core: ICoreWebView2,
    session: String,
    mut queue: VecDeque<(&'static str, Value)>,
    done: Box<dyn FnOnce()>,
) -> Result<()> {
    if let Some((name, params)) = queue.pop_front() {
        let next_core = core.clone();
        let next_session = session.clone();
        command(&core, &session, name, params, move || {
            if let Err(err) = sequence(next_core, next_session, queue, done) {
                eprintln!("CDP setup failed {}", err.code().0);
            }
        })
    } else {
        done();
        Ok(())
    }
}

fn configure(
    core: ICoreWebView2,
    session: String,
    base: &str,
    done: impl FnOnce() + 'static,
) -> Result<()> {
    let queue = VecDeque::from([
        (
            "Target.setAutoAttach",
            json!({"autoAttach":true,"waitForDebuggerOnStart":false,"flatten":true}),
        ),
        ("Runtime.enable", json!({})),
        ("Network.enable", json!({})),
        (
            "Fetch.enable",
            json!({"patterns":[{"urlPattern":format!("{base}/probe/*"),"requestStage":"Request"}]}),
        ),
    ]);
    sequence(core, session, queue, Box::new(done))
}

fn field<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or("-")
}

// Keep URLs, request headers and stacks out of the trace.
fn origin_class(url: &str, base: &str) -> &'static str {
    if url == base || url.starts_with(&format!("{base}/")) {
        "fixture"
    } else if url.starts_with(&format!("blob:{base}/")) {
        "fixture-blob"
    } else if url == "null" || url == "://" {
        "opaque"
    } else if url.starts_with("http://localhost:") {
        "second-origin"
    } else if url.is_empty() || url == "-" {
        "absent"
    } else {
        "other"
    }
}

fn event(core: ICoreWebView2, base: &str, session: &str, name: &str, data: Value) -> Result<()> {
    let sid = if session.is_empty() { "root" } else { session };
    match name {
        "Target.attachedToTarget" => {
            let target = &data["targetInfo"];
            let child = field(&data, "sessionId");
            println!(
                "ATTACH parent={sid} child={child} kind={} url={} opener={} openerFrame={} parentFrame={}",
                field(target, "type"),
                origin_class(field(target, "url"), base),
                field(target, "openerId"),
                field(target, "openerFrameId"),
                field(target, "parentFrameId")
            );
            configure(core, child.to_string(), base, || {})?;
        }
        "Target.detachedFromTarget" => {
            println!("DETACH parent={sid} child={}", field(&data, "sessionId"))
        }
        "Runtime.executionContextCreated" => {
            let context = &data["context"];
            println!(
                "CONTEXT sid={sid} origin={} frame={} default={}",
                origin_class(field(context, "origin"), base),
                field(&context["auxData"], "frameId"),
                context["auxData"]["isDefault"]
            );
        }
        "Network.requestWillBeSentExtraInfo" => {
            println!("EXTRA sid={sid} id={}", field(&data, "requestId"))
        }
        "Network.loadingFailed" => println!(
            "FAILED sid={sid} id={} canceled={}",
            field(&data, "requestId"),
            data["canceled"]
        ),
        "Fetch.requestPaused" | "Network.requestWillBeSent" => {
            let url = field(&data["request"], "url");
            let path = url.strip_prefix(&format!("{base}/probe/"));
            if let Some(path) =
                path.filter(|s| s.len() <= 16 && s.bytes().all(|c| c.is_ascii_lowercase()))
            {
                println!(
                    "{name} path={path} sid={sid} id={} networkId={} redirectedFrom={} frame={} type={} initiator={} document={} redirect={}",
                    field(&data, "requestId"),
                    field(&data, "networkId"),
                    field(&data, "redirectedRequestId"),
                    field(&data, "frameId"),
                    data.get("resourceType")
                        .or_else(|| data.get("type"))
                        .unwrap_or(&Value::Null),
                    field(&data["initiator"], "type"),
                    origin_class(field(&data, "documentURL"), base),
                    data.get("redirectResponse").is_some()
                );
            }
            if name == "Fetch.requestPaused" {
                let id = field(&data, "requestId");
                let (method, params) = if path == Some("fulfill")
                    && data["request"]["method"] == "GET"
                {
                    (
                        "Fetch.fulfillRequest",
                        json!({"requestId":id,"responseCode":200,"responseHeaders":[{"name":"Content-Type","value":"text/plain"},{"name":"Cache-Control","value":"no-store"}],"body":"Y2Rw"}),
                    )
                } else {
                    ("Fetch.continueRequest", json!({"requestId":id}))
                };
                command(&core, session, method, params, || {})?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn install(core: &ICoreWebView2, base: &str) -> Result<()> {
    let native: ICoreWebView2_22 = core.cast()?;
    let prefix = format!("{base}/probe/");
    unsafe {
        native.AddWebResourceRequestedFilterWithRequestSourceKinds(
            &HSTRING::from(format!("{prefix}*")),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        native.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let request = args.Request()?;
                    let mut url = PWSTR::null();
                    request.Uri(&mut url)?;
                    let url = take_pwstr(url);
                    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_NONE;
                    args.ResourceContext(&mut context)?;
                    args.cast::<ICoreWebView2WebResourceRequestedEventArgs2>()?
                        .RequestedSourceKind(&mut kind)?;
                    if let Some(path) = url
                        .strip_prefix(&prefix)
                        .filter(|s| s.len() <= 16 && s.bytes().all(|c| c.is_ascii_lowercase()))
                    {
                        let headers = request.Headers()?;
                        let mut presence = Vec::new();
                        for name in ["Referer", "Origin", "Sec-Fetch-Site"] {
                            let mut flag = windows::core::BOOL::default();
                            headers.Contains(&HSTRING::from(name), &mut flag)?;
                            presence.push(flag.as_bool());
                        }
                        println!(
                            "WRR path={path} kind={} context={} headers={presence:?}",
                            kind.0, context.0
                        );
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    for name in [
        "Target.attachedToTarget",
        "Target.detachedFromTarget",
        "Runtime.executionContextCreated",
        "Network.requestWillBeSent",
        "Network.requestWillBeSentExtraInfo",
        "Network.loadingFailed",
        "Fetch.requestPaused",
    ] {
        let receiver = unsafe { core.GetDevToolsProtocolEventReceiver(&HSTRING::from(name))? };
        let origin = base.to_string();
        let handler =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |core, args| {
                if let (Some(core), Some(args)) = (core, args) {
                    let mut session = PWSTR::null();
                    let mut params = PWSTR::null();
                    unsafe {
                        args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()?
                            .SessionId(&mut session)?;
                        args.ParameterObjectAsJson(&mut params)?;
                    }
                    let sid = take_pwstr(session);
                    let raw = take_pwstr(params);
                    if let Ok(data) = serde_json::from_str(&raw) {
                        event(core, &origin, &sid, name, data)?;
                    }
                }
                Ok(())
            }));
        // The isolated WebView owns these subscriptions for its entire lifetime.
        unsafe {
            receiver.add_DevToolsProtocolEventReceived(&handler, &mut 0)?;
        }
    }
    Ok(())
}

fn install_public_png(
    core: &ICoreWebView2,
    env: ICoreWebView2Environment,
    exact: String,
    snapshot: Option<Vec<u8>>,
) -> Result<()> {
    use windows::Win32::System::Com::{STREAM_SEEK_SET, StructuredStorage::CreateStreamOnHGlobal};

    let native: ICoreWebView2_22 = core.cast()?;
    unsafe {
        native.AddWebResourceRequestedFilterWithRequestSourceKinds(
            &HSTRING::from(&exact),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let request = args.Request()?;
            let mut uri = PWSTR::null();
            request.Uri(&mut uri)?;
            if take_pwstr(uri) != exact {
                return Ok(());
            }

            let bytes = snapshot.as_deref().unwrap_or(fixture::PNG);
            let stream = CreateStreamOnHGlobal(Default::default(), true)?;
            stream
                .Write(bytes.as_ptr().cast(), bytes.len() as u32, None)
                .ok()?;
            stream.SetSize(bytes.len() as u64)?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let response = env.CreateWebResourceResponse(
                &stream,
                200,
                windows::core::w!("OK"),
                &HSTRING::from(if snapshot.is_some() {
                    fixture::FOUNDRY_HEADERS.to_owned()
                } else {
                    fixture::png_headers()
                }),
            )?;
            args.SetResponse(&response)?;
            println!("PNG SetResponse bytes={}", bytes.len());
            Ok(())
        }));
        native.add_WebResourceRequested(&handler, &mut 0)
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop and the WebView2 Runtime"]
fn observe_worker_sessions() {
    let root = tempfile::tempdir().unwrap();
    let fixture = fixture::Fixture::start();
    let base = fixture.base.clone();
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    context.config_mut().identifier = "com.kirkozyrev.flc-ic.research".into();
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Root(root.path().into()));
    let profile = root.path().join("webview");
    let (observed, result) = mpsc::channel();
    let app = tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .any_thread()
        .setup(move |app| {
            let control = app.handle().clone();
            std::thread::spawn(move || {
                let _ = observed.send(fixture.finished.recv_timeout(Duration::from_secs(60)));
                drop(fixture);
                control.exit(0);
            });
            let app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let window = WebviewWindowBuilder::new(
                    &app,
                    "origin-probe",
                    WebviewUrl::External("about:blank".parse().unwrap()),
                )
                .visible(false)
                .focused(false)
                .data_directory(profile)
                .build()
                .unwrap();
                window
                    .with_webview(move |platform| {
                        let wry = platform
                            .downcast_ref::<tauri_runtime_wry::Webview>()
                            .unwrap();
                        let core = unsafe { wry.controller().CoreWebView2().unwrap() };
                        let mut version = PWSTR::null();
                        unsafe {
                            wry.environment()
                                .BrowserVersionString(&mut version)
                                .unwrap();
                        }
                        println!("WebView2 {}", take_pwstr(version));
                        if let Ok(mode) = std::env::var("FLC_RESEARCH_PUBLIC_PNG") {
                            assert!(matches!(mode.as_str(), "network" | "native"));
                            let snapshot = fixture::foundry_snapshot();
                            let (asset, page) = if snapshot.is_some() {
                                ("maps/server-test.png", "foundry-page")
                            } else {
                                ("public.png", "public-page")
                            };
                            if mode == "native" {
                                install_public_png(
                                    &core,
                                    wry.environment(),
                                    format!("{base}/{asset}"),
                                    snapshot,
                                )
                                .unwrap();
                            }
                            unsafe {
                                core.Navigate(&HSTRING::from(format!("{base}/{page}")))
                                    .unwrap();
                            }
                            return;
                        }
                        install(&core, &base).unwrap();
                        let url = HSTRING::from(format!("{base}/"));
                        configure(core.clone(), String::new(), &base, move || unsafe {
                            if std::env::var("FLC_RESEARCH_OPEN_DEVTOOLS").as_deref() == Ok("1") {
                                core.OpenDevToolsWindow().unwrap();
                                println!("WebView2 accepted OpenDevToolsWindow");
                            }
                            core.Navigate(&url).unwrap()
                        })
                        .unwrap();
                    })
                    .unwrap();
            });
            Ok(())
        })
        .build(context)
        .unwrap();
    app.run_return(|_, _| {});
    assert_eq!(
        result.recv().unwrap(),
        Ok(true),
        "loopback scenarios did not finish"
    );
}
