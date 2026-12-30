use super::{Asset, body::Body, diagnostics, diagnostics::event, load};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Url, WebviewWindow, WindowEvent, async_runtime};
use tokio::sync::{Semaphore, oneshot};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{NavigationStartingEventHandler, WebResourceRequestedEventHandler, take_pwstr};
use windows::core::{BOOL, Error, HSTRING, Interface, PWSTR, Result as ComResult, w};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static READERS: Semaphore = Semaphore::const_new(2);
const DOCUMENT: COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS =
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT;
const ALL: COREWEBVIEW2_WEB_RESOURCE_CONTEXT = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;

thread_local! {
    // WebView2 interfaces are apartment-bound. Workers dispatch numeric IDs back to this STA.
    static HANDLERS: RefCell<HashMap<u64, Registration>> = RefCell::default();
    static PENDING: RefCell<HashMap<u64, Pending>> = RefCell::default();
}

pub(crate) async fn configure(app: &AppHandle, url: &Url, incognito: bool) -> Option<Arc<Asset>> {
    if incognito || app.config().identifier != "com.kirkozyrev.flc-ic.baseline" {
        return None;
    }
    let dir = app.path().app_local_data_dir().ok()?.join("poc");
    let origin = url.origin();
    async_runtime::spawn_blocking(move || {
        diagnostics::start(&dir).ok()?;
        match load(&dir.join("interception.json")) {
            Ok(asset) if asset.target.origin() == origin => {
                event("POC_CONFIG_LOADED", 0, json!({}));
                Some(Arc::new(asset))
            }
            other => {
                let reason = other.err().unwrap_or("different_server");
                event("POC_DISABLED", 0, json!({ "reason": reason }));
                None
            }
        }
    })
    .await
    .ok()
    .flatten()
}

pub(crate) async fn register_before_navigation(window: &WebviewWindow, asset: Arc<Asset>) {
    let session = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let app = window.app_handle().clone();
    window.on_window_event(move |e| {
        if matches!(e, WindowEvent::Destroyed) {
            cancel(session, "window_closed");
            let registration = HANDLERS.with_borrow_mut(|map| map.remove(&session));
            drop(registration);
        }
    });
    let (done, ready) = oneshot::channel();
    let dispatched = window.with_webview(move |platform| {
        let wry = platform.downcast_ref::<tauri_runtime_wry::Webview>();
        match wry.map(|wry| register(wry, app, session, asset)) {
            Some(Ok(registration)) => {
                HANDLERS.with_borrow_mut(|map| map.insert(session, registration));
                let version = wry.and_then(|wry| {
                    string(|p| unsafe { wry.environment().BrowserVersionString(p) }).ok()
                });
                event(
                    "INTERCEPTOR_REGISTERED",
                    0,
                    json!({ "session": session, "webview2_version": version }),
                );
            }
            Some(Err(e)) => event(
                "POC_DISABLED",
                0,
                json!({ "reason": "registration_failed", "hresult": e.code().0 }),
            ),
            None => event("POC_DISABLED", 0, json!({ "reason": "not_wry" })),
        }
        let _ = done.send(());
    });
    if dispatched.is_err() || ready.await.is_err() {
        event(
            "POC_DISABLED",
            0,
            json!({ "reason": "webview_unavailable" }),
        );
    }
}

// Every successful registration has a corresponding removal, including partial setup.
struct Registration {
    core: ICoreWebView2_22,
    filter: HSTRING,
    resource_token: Option<i64>,
    navigation_token: Option<i64>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            if let Some(token) = self.resource_token {
                let _ = self.core.remove_WebResourceRequested(token);
            }
            if let Some(token) = self.navigation_token {
                let _ = self.core.remove_NavigationStarting(token);
            }
            let _ = self
                .core
                .RemoveWebResourceRequestedFilterWithRequestSourceKinds(
                    &self.filter,
                    ALL,
                    DOCUMENT,
                );
        }
    }
}

fn register(
    wry: &tauri_runtime_wry::Webview,
    app: AppHandle,
    session: u64,
    asset: Arc<Asset>,
) -> ComResult<Registration> {
    unsafe {
        let core: ICoreWebView2_22 = wry.controller().CoreWebView2()?.cast()?;
        let filter = HSTRING::from(asset.target.as_str());
        core.AddWebResourceRequestedFilterWithRequestSourceKinds(&filter, ALL, DOCUMENT)?;
        let mut installed = Registration {
            core,
            filter,
            resource_token: None,
            navigation_token: None,
        };
        let mut token = 0;
        installed.core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, _| {
                cancel(session, "navigation");
                Ok(())
            })),
            &mut token,
        )?;
        installed.navigation_token = Some(token);
        let env = wry.environment();
        installed.core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                if let (Some(core), Some(args)) = (sender, args) {
                    match decision(&core, &args, &asset) {
                        Ok(Decision::Intercept) => begin(&app, session, &env, args, &asset),
                        Ok(Decision::Unverified(details)) => event(
                            "NETWORK_FALLBACK",
                            NEXT_ID.fetch_add(1, Ordering::Relaxed),
                            details,
                        ),
                        Ok(Decision::Skip(reason)) => {
                            fallback(NEXT_ID.fetch_add(1, Ordering::Relaxed), reason)
                        }
                        Err(_) => fallback(
                            NEXT_ID.fetch_add(1, Ordering::Relaxed),
                            "request_metadata_unavailable",
                        ),
                        Ok(Decision::Unrelated) => {}
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        installed.resource_token = Some(token);
        Ok(installed)
    }
}

fn string(get: impl FnOnce(*mut PWSTR) -> ComResult<()>) -> ComResult<String> {
    let mut ptr = PWSTR::null();
    get(&mut ptr)?;
    Ok(take_pwstr(ptr))
}

fn header(headers: &ICoreWebView2HttpRequestHeaders, name: &str) -> ComResult<Option<String>> {
    let name = HSTRING::from(name);
    let mut present = BOOL::default();
    unsafe {
        headers.Contains(&name, &mut present)?;
        if present.as_bool() {
            return string(|ptr| headers.GetHeader(&name, ptr)).map(Some);
        }
    }
    Ok(None)
}

enum Decision {
    Unrelated,
    Unverified(serde_json::Value),
    Skip(&'static str),
    Intercept,
}

fn decision(
    core: &ICoreWebView2,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
    asset: &Asset,
) -> ComResult<Decision> {
    unsafe {
        let req = args.Request()?;
        let uri = string(|p| req.Uri(p))?;
        if uri != asset.target.as_str() {
            return Ok(Decision::Unrelated);
        }
        if !asset.matches(
            &string(|p| req.Method(p))?,
            &uri,
            &string(|p| core.Source(p))?,
        ) {
            return Ok(Decision::Skip("method_or_document_origin"));
        }
        let mut context = ALL;
        args.ResourceContext(&mut context)?;
        if !matches!(
            context,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        ) {
            return Ok(Decision::Skip("resource_context"));
        }
        let mut kind = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_NONE;
        args.cast::<ICoreWebView2WebResourceRequestedEventArgs2>()?
            .RequestedSourceKind(&mut kind)?;
        // windows-core maps a successful null interface result (the usual empty GET body)
        // to Error::empty(). Treat actual HRESULT failures as ineligible too.
        if kind != DOCUMENT || !matches!(req.Content(), Err(e) if e.code() == Error::empty().code())
        {
            return Ok(Decision::Skip("source_kind_or_body"));
        }
        let headers = req.Headers()?;
        for name in [
            "Range",
            "If-Range",
            "If-Match",
            "If-None-Match",
            "If-Modified-Since",
            "If-Unmodified-Since",
            "Authorization",
            "Proxy-Authorization",
        ] {
            let mut present = BOOL::default();
            headers.Contains(&HSTRING::from(name), &mut present)?;
            if present.as_bool() {
                return Ok(Decision::Skip("range_conditional_or_auth"));
            }
        }
        let site = header(&headers, "Sec-Fetch-Site")?;
        let referer = header(&headers, "Referer")?;
        let origin = header(&headers, "Origin")?;
        Ok(
            if asset.same_origin_request(site.as_deref(), referer.as_deref(), origin.as_deref()) {
                Decision::Intercept
            } else {
                let referer_class = match referer.as_deref() {
                    None => "missing",
                    Some("") => "empty",
                    Some(s) => match Url::parse(s) {
                        Err(_) => "invalid",
                        Ok(url) if url.scheme() == "blob" => "blob",
                        Ok(url) if url.origin() == asset.target.origin() => "same-origin",
                        Ok(_) => "cross-origin",
                    },
                };
                let site_class = match site.as_deref() {
                    None => "missing",
                    Some("") => "empty",
                    Some(value @ ("same-origin" | "same-site" | "cross-site" | "none")) => value,
                    Some(_) => "invalid",
                };
                Decision::Unverified(json!({
                    "reason": "unverified_initiator", "resource_context": context.0,
                    "requested_source_kind": kind.0, "window_same_origin": true,
                    "has_referer": referer.is_some(), "referer_class": referer_class,
                    "has_sec_fetch_site": site.is_some(), "sec_fetch_site_class": site_class,
                    "has_origin": origin.is_some(), "origin_matches": origin.as_deref().map(|s| asset.same_origin(s))
                }))
            },
        )
    }
}

struct Pending {
    id: u64,
    started: Instant,
    env: ICoreWebView2Environment,
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
    cancelled: Arc<AtomicBool>,
}

impl Pending {
    fn respond(&self, body: Body, mime: &str) -> ComResult<()> {
        let headers = HSTRING::from(format!(
            "Content-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n",
            body.size
        ));
        let stream = body.into_stream()?;
        unsafe {
            let response = self
                .env
                .CreateWebResourceResponse(&stream, 200, w!("OK"), &headers)?;
            self.args.SetResponse(&response)
        }
    }

    fn complete(&mut self) -> bool {
        let Some(deferral) = self.deferral.take() else {
            return true;
        };
        self.cancelled.store(true, Ordering::Relaxed);
        let ok = unsafe { deferral.Complete() }.is_ok();
        if !ok {
            event(
                "LOCAL_ASSET_ERROR",
                self.id,
                json!({ "reason": "complete_failed" }),
            );
        }
        ok
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.complete();
    }
}

fn fallback(id: u64, reason: &'static str) {
    event("NETWORK_FALLBACK", id, json!({ "reason": reason }));
}

fn cancel(session: u64, reason: &'static str) {
    let pending = PENDING.with_borrow_mut(|map| map.remove(&session));
    if let Some(mut pending) = pending {
        fallback(pending.id, reason);
        pending.complete();
    }
}

fn begin(
    app: &AppHandle,
    session: u64,
    env: &ICoreWebView2Environment,
    args: ICoreWebView2WebResourceRequestedEventArgs,
    asset: &Arc<Asset>,
) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let started = Instant::now();
    event("ASSET_INTERCEPTED", id, json!({ "session": session }));
    if PENDING.with_borrow(|map| map.contains_key(&session)) {
        return fallback(id, "window_busy");
    }
    let Ok(permit) = READERS.try_acquire() else {
        return fallback(id, "readers_busy");
    };
    let Ok(deferral) = (unsafe { args.GetDeferral() }) else {
        return fallback(id, "no_deferral");
    };
    let cancelled = Arc::new(AtomicBool::new(false));
    PENDING.with_borrow_mut(|map| {
        map.insert(
            session,
            Pending {
                id,
                started,
                env: env.clone(),
                args,
                deferral: Some(deferral),
                cancelled: Arc::clone(&cancelled),
            },
        )
    });
    let app = app.clone();
    let asset = Arc::clone(asset);
    let read_asset = Arc::clone(&asset);
    async_runtime::spawn(async move {
        let worker = async_runtime::spawn_blocking(move || {
            let read_started = Instant::now();
            let result = Body::read(&read_asset, || cancelled.load(Ordering::Relaxed));
            (result, read_started.elapsed(), permit)
        });
        let result = match tokio::time::timeout(Duration::from_secs(10), worker).await {
            Ok(Ok((result, elapsed, permit))) => {
                result.map(|body| (body, elapsed, permit)).map_err(|e| {
                    if e.kind() == io::ErrorKind::NotFound {
                        "missing"
                    } else {
                        "read_failed"
                    }
                })
            }
            Ok(Err(_)) => Err("worker_failed"),
            Err(_) => Err("read_timeout"),
        };
        let _ = app.run_on_main_thread(move || finish(session, id, result, &asset));
    });
}

fn finish(
    session: u64,
    id: u64,
    result: Result<(Body, Duration, tokio::sync::SemaphorePermit<'static>), &'static str>,
    asset: &Asset,
) {
    let pending = PENDING.with_borrow_mut(|map| {
        if map.get(&session)?.id == id {
            map.remove(&session)
        } else {
            None
        }
    });
    let Some(mut pending) = pending else { return };
    let outcome = result.and_then(|(body, elapsed, _permit)| {
        let core = HANDLERS.with_borrow(|map| map.get(&session).map(|r| r.core.clone()));
        if !matches!(
            core.and_then(|c| decision(&c, &pending.args, asset).ok()),
            Some(Decision::Intercept)
        ) {
            return Err("request_changed");
        }
        let bytes = body.size;
        event("LOCAL_ASSET_HIT", id, json!({ "bytes": bytes }));
        pending
            .respond(body, asset.mime)
            .map_err(|_| "response_failed")?;
        Ok((bytes, elapsed))
    });
    let started = pending.started;
    let completed = pending.complete();
    match outcome {
        Ok((bytes, read)) if completed => event(
            "LOCAL_ASSET_SERVED",
            id,
            json!({
                "bytes": bytes, "read_us": read.as_micros() as u64,
                "total_us": started.elapsed().as_micros() as u64, "status": 200
            }),
        ),
        Err(reason) => {
            let name = if reason == "missing" {
                "LOCAL_ASSET_MISS"
            } else {
                "LOCAL_ASSET_ERROR"
            };
            event(name, id, json!({ "reason": reason }));
            fallback(id, reason);
        }
        _ => {}
    }
}
