use std::{
    cell::RefCell,
    fmt, fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream},
    num::NonZeroU32,
    path::Path,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use base64::Engine as _;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use tungstenite::{protocol::WebSocketConfig, Message, WebSocket};

mod export_measure;
mod network;
pub use export_measure::{
    decode_export_measurement, execute_export_capture, export_operation_deadline, measure_export,
    measurement_error, wait_for_export_measure_ready, BackgroundCaptureMode,
    ExportMeasurementDiagnostic, EXPORT_MEASUREMENT_PAGE_TIMEOUT, EXPORT_QUIET_PERIOD,
};
use network::NetworkActivity;
pub use network::{ExportNetworkTracking, NetworkIdleOutcome, SettledExportPage};

pub const DEVTOOLS_PORT_FILE: &str = "DevToolsActivePort";
const HTTP_RESPONSE_LIMIT: usize = 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const FULLSCREEN_RETRY_INTERVAL: Duration = Duration::from_secs(1);
const FULLSCREEN_STABLE: Duration = Duration::from_secs(1);
// #430 requires waiting for a descheduled stderr reader to reach EOF. An
// unbounded join made the never-settling PPTX failure take 46s when Chrome
// descendants held the pipe open; bound that wait without losing normal EOF.
pub const CHROME_STDERR_EOF_TIMEOUT: Duration = Duration::from_secs(3);
// Total expression: it must never throw. The poll can land in a freshly
// created document before `<html>` is inserted, where `documentElement` is
// null (measured on CI, issue #418) — that window is "not ready", not an
// error. The `?? null` keeps the result null-or-string, so the strict
// RemoteObject decoding below stays exhaustive.
const PDF_FLATTENED_EXPRESSION: &str =
    "document.documentElement?.getAttribute('data-peitho-pdf-flattened') ?? null";
pub const SHADOW_MOUNTED_ERROR_EXPRESSION: &str =
    "document.documentElement?.getAttribute('data-peitho-shadow-mounted-error') ?? null";
pub const PDF_STEP_PAGES_ERROR_EXPRESSION: &str =
    "document.documentElement?.getAttribute('data-peitho-pdf-step-pages-error') ?? null";
const OG_READY_EXPRESSION: &str =
    "document.documentElement?.getAttribute('data-peitho-og-ready') ?? null";
const OG_ERROR_EXPRESSION: &str =
    "document.documentElement?.getAttribute('data-peitho-og-error') ?? null";

pub fn wait_for_devtools_port(
    profile: &Path,
    deadline: Instant,
    mut ensure_chrome_running: impl FnMut() -> miette::Result<()>,
) -> miette::Result<u16> {
    let port_file = profile.join(DEVTOOLS_PORT_FILE);
    loop {
        match fs::read_to_string(&port_file) {
            Ok(contents) if !contents.trim().is_empty() => {
                return parse_devtools_active_port(&contents);
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(miette::miette!(
                    "failed to read Chrome {DEVTOOLS_PORT_FILE} at {}: {err}",
                    port_file.display()
                ));
            }
        }

        ensure_chrome_running()?;
        sleep_for_poll(deadline, "waiting for Chrome DevToolsActivePort")?;
    }
}

fn parse_devtools_active_port(contents: &str) -> miette::Result<u16> {
    let first_line = contents.lines().next().ok_or_else(|| {
        miette::miette!("Chrome DevToolsActivePort is empty; expected a port on its first line")
    })?;
    let port = first_line.trim().parse::<u16>().map_err(|err| {
        miette::miette!("invalid Chrome DevToolsActivePort first line {first_line:?}: {err}")
    })?;
    if port == 0 {
        return Err(miette::miette!(
            "invalid Chrome DevToolsActivePort first line: port must be non-zero"
        ));
    }
    Ok(port)
}

pub fn fetch_page_websocket_url(port: u16, deadline: Instant) -> miette::Result<String> {
    wait_for_page_websocket_url_with(deadline, |attempt_deadline| {
        fetch_page_websocket_url_once(port, attempt_deadline)
    })
}

fn wait_for_page_websocket_url_with(
    deadline: Instant,
    mut fetch: impl FnMut(Instant) -> miette::Result<Option<String>>,
) -> miette::Result<String> {
    loop {
        if let Some(url) = fetch(deadline)? {
            return Ok(url);
        }
        sleep_for_poll(
            deadline,
            "waiting for Chrome page target with a WebSocket URL",
        )?;
    }
}

fn fetch_page_websocket_url_once(port: u16, deadline: Instant) -> miette::Result<Option<String>> {
    let address = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let connect_timeout = remaining(deadline, "connecting to Chrome's target list")?;
    let mut stream = TcpStream::connect_timeout(&address, connect_timeout).map_err(|err| {
        miette::miette!("failed to connect to Chrome target list at {address}: {err}")
    })?;
    configure_stream_deadline(&stream, deadline, "requesting Chrome's target list")?;

    let request =
        format!("GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(|err| {
        miette::miette!("failed to request Chrome target list from {address}: {err}")
    })?;

    let mut response = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        if let Some(body) = parse_http_body(&response)? {
            return parse_page_websocket_url(body);
        }
        if response.len() >= HTTP_RESPONSE_LIMIT {
            return Err(miette::miette!(
                "Chrome target list response exceeded {HTTP_RESPONSE_LIMIT} bytes"
            ));
        }

        configure_stream_deadline(&stream, deadline, "reading Chrome's target list")?;
        let read = stream.read(&mut buffer).map_err(|err| {
            if is_timeout(&err) {
                miette::miette!("timed out reading Chrome's target list")
            } else {
                miette::miette!("failed to read Chrome's target list: {err}")
            }
        })?;
        if read == 0 {
            return Err(miette::miette!(
                "Chrome closed its target-list connection before the Content-Length body was complete"
            ));
        }
        response.extend_from_slice(&buffer[..read]);
    }
}

fn parse_http_body(response: &[u8]) -> miette::Result<Option<&[u8]>> {
    let Some(header_end) = find_bytes(response, b"\r\n\r\n") else {
        return Ok(None);
    };
    let headers = std::str::from_utf8(&response[..header_end]).map_err(|err| {
        miette::miette!("Chrome target list returned non-UTF-8 HTTP headers: {err}")
    })?;
    let mut lines = headers.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| miette::miette!("Chrome target list returned an empty HTTP response"))?;
    let status = status_line
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| {
            miette::miette!(
                "Chrome target list returned an invalid HTTP status line: {status_line}"
            )
        })?;
    if !(200..300).contains(&status) {
        return Err(miette::miette!(
            "Chrome target list returned HTTP status {status}"
        ));
    }

    let content_length = lines
        .filter_map(|line| line.split_once(':'))
        .find_map(|(name, value)| {
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then_some(value.trim())
        })
        .ok_or_else(|| {
            miette::miette!(
                "Chrome target list response is missing Content-Length; refusing to wait for EOF"
            )
        })?
        .parse::<usize>()
        .map_err(|err| {
            miette::miette!("Chrome target list returned an invalid Content-Length: {err}")
        })?;
    if content_length > HTTP_RESPONSE_LIMIT {
        return Err(miette::miette!(
            "Chrome target list Content-Length {content_length} exceeds {HTTP_RESPONSE_LIMIT} bytes"
        ));
    }

    let body_start = header_end + 4;
    let available = response.len().saturating_sub(body_start);
    if available < content_length {
        return Ok(None);
    }
    Ok(Some(&response[body_start..body_start + content_length]))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[derive(Deserialize)]
struct Target {
    #[serde(rename = "type")]
    target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    websocket_debugger_url: Option<String>,
}

fn parse_page_websocket_url(body: &[u8]) -> miette::Result<Option<String>> {
    let targets: Vec<Target> = serde_json::from_slice(body)
        .map_err(|err| miette::miette!("failed to parse Chrome target list JSON: {err}"))?;
    Ok(targets.into_iter().find_map(|target| {
        (target.target_type == "page")
            .then_some(target.websocket_debugger_url)
            .flatten()
    }))
}

fn loopback_websocket_url(port: u16, discovered_url: &str) -> miette::Result<String> {
    let remainder = discovered_url.strip_prefix("ws://").ok_or_else(|| {
        miette::miette!("Chrome page target returned a non-ws WebSocket URL: {discovered_url}")
    })?;
    let path_start = remainder.find('/').ok_or_else(|| {
        miette::miette!(
            "Chrome page target returned a WebSocket URL without a path: {discovered_url}"
        )
    })?;
    if path_start == 0 {
        return Err(miette::miette!(
            "Chrome page target returned a WebSocket URL without a host: {discovered_url}"
        ));
    }
    Ok(format!("ws://127.0.0.1:{port}{}", &remainder[path_start..]))
}

/// The sole WebSocket config source for `CdpClient::connect`, via
/// `connect_cdp_websocket`. The config test below fixes this unbounded-PDF
/// contract; callers must not perform a CDP handshake outside that helper.
fn cdp_websocket_config() -> WebSocketConfig {
    // Page.printToPDF returns the complete base64 PDF in one frame. The peer is
    // our trusted Chrome process on loopback, and PDF size has no inherent
    // bound, so tungstenite's defensive message and frame limits do not apply.
    WebSocketConfig::default()
        .max_message_size(None)
        .max_frame_size(None)
}

/// Performs the only WebSocket handshake used by `CdpClient::connect`, always
/// applying `cdp_websocket_config` rather than tungstenite's size-limited
/// defaults.
fn connect_cdp_websocket(url: &str, stream: TcpStream) -> miette::Result<WebSocket<TcpStream>> {
    let (socket, _) =
        tungstenite::client::client_with_config(url, stream, Some(cdp_websocket_config()))
            .map_err(|err| miette::miette!("failed to open Chrome CDP WebSocket: {err}"))?;
    Ok(socket)
}

/// A non-zero frontend node id obtained from Chrome's DOM domain.
#[derive(Clone, Copy, Debug)]
pub struct NodeId(NonZeroU32);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformFontUsage {
    pub family_name: String,
    pub post_script_name: Option<String>,
    pub is_custom_font: bool,
    pub glyph_count: u64,
}

/// Actual platform fonts for the queried node's whole subtree, aggregated per
/// platform font, including fallback fonts. Report order is not document order
/// (measured 2026-12-03, Chrome 158 on macOS).
/// For a specific run's font (Task 11), query a node whose subtree is exactly
/// that run. This report never selects a family from the declared CSS list.
#[derive(Debug)]
pub struct PlatformFontReport(Vec<PlatformFontUsage>);

impl PlatformFontReport {
    pub fn fonts(&self) -> &[PlatformFontUsage] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DeviceMetrics {
    width: u32,
    height: u32,
    device_scale_factor: f64,
}

impl DeviceMetrics {
    pub fn new(width: u32, height: u32, device_scale_factor: f64) -> miette::Result<Self> {
        if !(1..=10_000_000).contains(&width)
            || !(1..=10_000_000).contains(&height)
            || !device_scale_factor.is_finite()
            || device_scale_factor <= 0.0
        {
            return Err(miette::miette!("Chrome device metrics require width/height in 1..=10000000 and a finite, positive device scale factor"));
        }
        Ok(Self {
            width,
            height,
            device_scale_factor,
        })
    }
}

/// A document-coordinate clip in CSS pixels. Fractional and off-viewport
/// coordinates beyond the right/bottom edges are retained; origins must be
/// non-negative. Raster density belongs to DeviceMetrics.
#[derive(Clone, Copy, Debug)]
pub struct ScreenshotClip {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl ScreenshotClip {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> miette::Result<Self> {
        if ![x, y, width, height].iter().all(|value| value.is_finite())
            || x < 0.0
            || y < 0.0
            || width <= 0.0
            || height <= 0.0
        {
            return Err(miette::miette!("Chrome screenshot clip requires finite, non-negative origins and finite, positive width/height"));
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum PngEncoding {
    Default,
    Fast,
}

/// A viewport-limited PNG request with a document-coordinate clip. Export
/// documents must use `CdpClient::capture_in_viewport`, which scrolls and checks
/// containment before capture. There is no beyond-viewport request option.
///
/// ```
/// use peitho::cdp::{PngCaptureRequest, ScreenshotClip};
/// let clip = ScreenshotClip::new(1600.0, 2000.0, 800.0, 600.0).unwrap();
/// let _request = PngCaptureRequest::new(clip);
/// ```
///
/// ```compile_fail
/// use peitho::cdp::{CdpClient, PngCaptureRequest};
/// fn bypass_scroll(client: &mut CdpClient, request: PngCaptureRequest) {
///     client.page_capture_screenshot(request, std::time::Instant::now());
/// }
/// ```
///
/// ```compile_fail
/// use peitho::cdp::{PngCaptureRequest, ScreenshotClip};
/// fn replace_clip(request: &mut PngCaptureRequest, clip: ScreenshotClip) {
///     request.clip = clip;
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct PngCaptureRequest {
    clip: ScreenshotClip,
    encoding: PngEncoding,
}

impl PngCaptureRequest {
    pub fn new(clip: ScreenshotClip) -> Self {
        Self {
            clip,
            encoding: PngEncoding::Default,
        }
    }

    /// Use Chrome's fast lossless PNG encoder with the same viewport limit.
    pub fn fast(clip: ScreenshotClip) -> Self {
        Self {
            encoding: PngEncoding::Fast,
            ..Self::new(clip)
        }
    }

    fn for_og(metrics: DeviceMetrics) -> Self {
        // The same validated metrics are applied to Chrome by capture_og_png,
        // so this private clip is exactly the viewport, at device scale 1.
        Self {
            clip: ScreenshotClip {
                x: 0.0,
                y: 0.0,
                width: f64::from(metrics.width),
                height: f64::from(metrics.height),
            },
            encoding: PngEncoding::Default,
        }
    }

    fn parameters(self) -> Value {
        let clip = self.clip;
        let mut params = json!({"format": "png"});
        params["clip"] = json!({
            "x": cdp_number(clip.x), "y": cdp_number(clip.y),
            "width": cdp_number(clip.width), "height": cdp_number(clip.height), "scale": 1
        });
        if matches!(self.encoding, PngEncoding::Fast) {
            params["optimizeForSpeed"] = json!(true);
        }
        params
    }
}

// Validated clips/metrics retain OG's original integer spelling when possible;
// fractional and large values keep their floating-point representation.
fn cdp_number(value: f64) -> Value {
    if (0.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 {
        json!(value as u32)
    } else {
        json!(value)
    }
}

/// Base64-decoded file bytes with a PNG signature, not decoded pixels.
/// Only the screenshot response decoder can construct this value.
#[derive(Debug)]
pub struct CapturedPng(Vec<u8>);

impl AsRef<[u8]> for CapturedPng {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

enum EvaluationMode {
    Immediate,
    AwaitPromise,
}

impl EvaluationMode {
    fn parameters(self, expression: &str) -> Value {
        let mut params = json!({"expression": expression, "returnByValue": true});
        if matches!(self, Self::AwaitPromise) {
            params["awaitPromise"] = json!(true);
        }
        params
    }
}

pub struct CdpClient {
    socket: WebSocket<TcpStream>,
    next_id: u64,
    network: Option<Rc<RefCell<NetworkActivity>>>,
}

impl CdpClient {
    pub fn connect(port: u16, discovered_url: &str, deadline: Instant) -> miette::Result<Self> {
        let url = loopback_websocket_url(port, discovered_url)?;
        let address = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let connect_timeout = remaining(deadline, "connecting to Chrome's CDP WebSocket")?;
        let stream = TcpStream::connect_timeout(&address, connect_timeout).map_err(|err| {
            miette::miette!("failed to connect to Chrome CDP WebSocket at {address}: {err}")
        })?;
        stream
            .set_nodelay(true)
            .map_err(|err| miette::miette!("failed to configure Chrome CDP socket: {err}"))?;
        configure_stream_deadline(&stream, deadline, "opening Chrome's CDP WebSocket")?;
        let socket = connect_cdp_websocket(url.as_str(), stream)?;
        Ok(Self {
            socket,
            next_id: 1,
            network: None,
        })
    }

    pub fn page_enable(&mut self, deadline: Instant) -> miette::Result<()> {
        self.call("Page.enable", json!({}), deadline).map(|_| ())
    }

    /// Export measurement opts in before navigation; other CDP users keep discarding events.
    pub fn enable_network_tracking(
        &mut self,
        deadline: Instant,
    ) -> miette::Result<ExportNetworkTracking<'_>> {
        let activity = Rc::new(RefCell::new(NetworkActivity::new(Instant::now())));
        self.network = Some(Rc::clone(&activity));
        let tracking = ExportNetworkTracking::new(self, activity);
        // The handle also clears tracking if enabling fails.
        let mut tracking = tracking;
        tracking.call("Network.enable", json!({}), deadline)?;
        Ok(tracking)
    }

    pub fn dom_enable(&mut self, deadline: Instant) -> miette::Result<()> {
        self.call("DOM.enable", json!({}), deadline).map(|_| ())
    }

    pub fn css_enable(&mut self, deadline: Instant) -> miette::Result<()> {
        self.call("CSS.enable", json!({}), deadline).map(|_| ())
    }

    pub fn dom_document(&mut self, deadline: Instant) -> miette::Result<NodeId> {
        let result = self.call("DOM.getDocument", json!({}), deadline)?;
        decode_node_id(result.pointer("/root/nodeId"), "DOM.getDocument")
    }

    pub fn dom_query_selector(
        &mut self,
        root: NodeId,
        selector: &str,
        deadline: Instant,
    ) -> miette::Result<NodeId> {
        let result = self.call(
            "DOM.querySelector",
            json!({"nodeId": root.0, "selector": selector}),
            deadline,
        )?;
        decode_node_id(
            result.get("nodeId"),
            &format!("DOM.querySelector({selector:?})"),
        )
    }

    /// Aggregate platform-font usage across the node's whole subtree, per
    /// platform font. Entry order is not document order (measured 2026-12-03,
    /// Chrome 158 on macOS). A Task 11 run probe must query a node whose subtree
    /// is exactly that run.
    pub fn platform_fonts_for_node(
        &mut self,
        node: NodeId,
        deadline: Instant,
    ) -> miette::Result<PlatformFontReport> {
        let result = self.call(
            "CSS.getPlatformFontsForNode",
            json!({"nodeId": node.0}),
            deadline,
        )?;
        decode_platform_fonts(result)
    }

    pub fn browser_version(&mut self, deadline: Instant) -> miette::Result<String> {
        let result = self.call("Browser.getVersion", json!({}), deadline)?;
        result
            .get("product")
            .and_then(Value::as_str)
            .filter(|product| !product.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                miette::miette!("Chrome Browser.getVersion response omitted its product version")
            })
    }

    /// Evaluate once by value, awaiting a promise before deserializing its JSON result.
    pub fn evaluate_json<T: DeserializeOwned>(
        &mut self,
        expression: &str,
        deadline: Instant,
    ) -> miette::Result<T> {
        decode_evaluation(&self.runtime_evaluate(
            expression,
            EvaluationMode::AwaitPromise,
            deadline,
        )?)
    }

    fn runtime_evaluate(
        &mut self,
        expression: &str,
        mode: EvaluationMode,
        deadline: Instant,
    ) -> miette::Result<Value> {
        self.call("Runtime.evaluate", mode.parameters(expression), deadline)
    }

    pub fn page_navigate(&mut self, url: &str, deadline: Instant) -> miette::Result<()> {
        self.navigate_to(url, "PDF workspace", deadline)
    }

    pub fn navigate_to(&mut self, url: &str, label: &str, deadline: Instant) -> miette::Result<()> {
        let result = self.call("Page.navigate", json!({ "url": url }), deadline)?;
        if let Some(error_text) = result.get("errorText").and_then(Value::as_str) {
            if !error_text.is_empty() {
                return Err(miette::miette!(
                    "Chrome failed to navigate to {label}: {error_text}"
                ));
            }
        }
        Ok(())
    }

    pub fn pdf_flattening_ready(&mut self, deadline: Instant) -> miette::Result<bool> {
        self.attribute_ready(PDF_FLATTENED_EXPRESSION, "PDF flattening", deadline)
    }

    fn attribute_ready(
        &mut self,
        expression: &str,
        label: &str,
        deadline: Instant,
    ) -> miette::Result<bool> {
        let result = self.runtime_evaluate(expression, EvaluationMode::Immediate, deadline)?;
        decode_attribute_evaluation(&result, label, AttributePurpose::Readiness)
            .map(|value| value.is_some())
    }

    /// Poll a null-or-string attribute through the readiness-only navigation
    /// retry seam. Other Runtime.evaluate calls are never retried.
    pub fn wait_for_attribute_ready(
        &mut self,
        attribute: &str,
        label: &str,
        deadline: Instant,
    ) -> miette::Result<()> {
        let encoded = serde_json::to_string(attribute)
            .map_err(|err| miette::miette!("failed to encode Chrome readiness attribute: {err}"))?;
        let expression = format!("document.documentElement?.getAttribute({encoded}) ?? null");
        wait_for_readiness_with(deadline, label, attribute, |attempt_deadline| {
            self.attribute_ready(&expression, label, attempt_deadline)
        })
    }

    pub fn ensure_status_succeeded(
        &mut self,
        expression: &str,
        label: &str,
        deadline: Instant,
    ) -> miette::Result<()> {
        let result = self.runtime_evaluate(expression, EvaluationMode::Immediate, deadline)?;
        validate_status_evaluation(&result, label)
    }

    pub fn page_print_to_pdf(&mut self, deadline: Instant) -> miette::Result<Vec<u8>> {
        let result = self.call(
            "Page.printToPDF",
            json!({
                "printBackground": true,
                "preferCSSPageSize": true,
                "displayHeaderFooter": false
            }),
            deadline,
        )?;
        let encoded = result.get("data").and_then(Value::as_str).ok_or_else(|| {
            miette::miette!("Chrome Page.printToPDF response omitted base64 PDF data")
        })?;
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| miette::miette!("Chrome returned invalid base64 PDF data: {err}"))
    }

    pub fn capture_og_png(
        &mut self,
        url: &str,
        width: u32,
        height: u32,
        deadline: Instant,
    ) -> miette::Result<CapturedPng> {
        let metrics = DeviceMetrics::new(width, height, 1.0)?;
        self.set_device_metrics(metrics, deadline)?;
        self.page_enable(deadline)?;
        self.navigate_to(url, "OG capture page", deadline)?;
        wait_for_og_ready(self, deadline)?;
        self.ensure_status_succeeded(OG_ERROR_EXPRESSION, "OG slide initialization", deadline)?;
        self.page_capture_screenshot(PngCaptureRequest::for_og(metrics), deadline)
    }

    pub fn set_device_metrics(
        &mut self,
        metrics: DeviceMetrics,
        deadline: Instant,
    ) -> miette::Result<()> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": metrics.width, "height": metrics.height,
                "deviceScaleFactor": cdp_number(metrics.device_scale_factor), "mobile": false
            }),
            deadline,
        )
        .map(|_| ())
    }

    fn page_capture_screenshot(
        &mut self,
        request: PngCaptureRequest,
        deadline: Instant,
    ) -> miette::Result<CapturedPng> {
        let result = self.call("Page.captureScreenshot", request.parameters(), deadline)?;
        decode_png_capture(&result)
    }

    /// Raster isolation needs alpha outside the fragment, rather than Chrome's
    /// default white canvas. Reset the override before capturing backgrounds.
    pub fn set_transparent_capture_background(
        &mut self,
        transparent: bool,
        deadline: Instant,
    ) -> miette::Result<()> {
        let params = if transparent {
            json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}})
        } else {
            json!({})
        };
        self.call(
            "Emulation.setDefaultBackgroundColorOverride",
            params,
            deadline,
        )
        .map(|_| ())
    }

    /// Fullscreen the window holding this page target, first moving it to
    /// `position` (Chrome's top-left screen coordinates) so the fullscreen
    /// lands on the display containing that point. Chrome 155 ignores
    /// `--start-fullscreen` and off-primary `--window-position` (Issue #683).
    pub fn fullscreen_window(
        &mut self,
        position: Option<(i32, i32)>,
        deadline: Instant,
        observe: &mut dyn FnMut(&str, Value),
    ) -> miette::Result<()> {
        let window = self.call("Browser.getWindowForTarget", json!({}), deadline)?;
        let window_id = window
            .get("windowId")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                miette::miette!("Chrome Browser.getWindowForTarget response omitted windowId")
            })?;
        // A successful response is no evidence: right after launch, and while
        // another window is mid-transition, Chrome reports `fullscreen` and
        // then falls back to `normal` 100-200 ms later (measured on Chrome
        // 155, Issue #683). Only a state that holds counts; a fallback is
        // re-requested.
        let mut last_request: Option<Instant> = None;
        let mut fullscreen_since: Option<Instant> = None;
        loop {
            let bounds = self.call(
                "Browser.getWindowBounds",
                json!({ "windowId": window_id }),
                deadline,
            )?;
            let state = bounds
                .pointer("/bounds/windowState")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    miette::miette!("Chrome Browser.getWindowBounds response omitted windowState")
                })?;
            if state == "fullscreen" {
                let since = *fullscreen_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= FULLSCREEN_STABLE {
                    observe("done", bounds);
                    return Ok(());
                }
            } else {
                fullscreen_since = None;
            }
            let due = last_request.is_none_or(|at| at.elapsed() >= FULLSCREEN_RETRY_INTERVAL);
            if state == "normal" && due {
                if let Some((left, top)) = position {
                    self.call(
                        "Browser.setWindowBounds",
                        json!({
                            "windowId": window_id,
                            "bounds": { "left": left, "top": top, "windowState": "normal" }
                        }),
                        deadline,
                    )?;
                }
                observe("request", bounds);
                self.call(
                    "Browser.setWindowBounds",
                    json!({ "windowId": window_id, "bounds": { "windowState": "fullscreen" } }),
                    deadline,
                )?;
                last_request = Some(Instant::now());
            }
            sleep_for_poll(
                deadline,
                "waiting for the Chrome window to enter fullscreen",
            )?;
        }
    }

    pub fn browser_close(&mut self, deadline: Instant) -> miette::Result<()> {
        self.call("Browser.close", json!({}), deadline).map(|_| ())
    }

    fn call(&mut self, method: &str, params: Value, deadline: Instant) -> miette::Result<Value> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| miette::miette!("Chrome CDP command id overflow"))?;
        let request = json!({ "id": id, "method": method, "params": params }).to_string();
        let socket = &mut self.socket;

        configure_stream_deadline(socket.get_mut(), deadline, "sending a Chrome CDP command")?;
        socket
            .send(Message::Text(request.into()))
            .map_err(|err| websocket_error(method, err))?;

        loop {
            configure_stream_deadline(
                socket.get_mut(),
                deadline,
                "waiting for a Chrome CDP response",
            )?;
            match socket.read().map_err(|err| websocket_error(method, err))? {
                Message::Text(text) => {
                    let mut network = self.network.as_ref().map(|activity| activity.borrow_mut());
                    if let Some(result) =
                        correlate_cdp_response(text.as_str(), id, network.as_deref_mut())?
                    {
                        return Ok(result);
                    }
                }
                Message::Close(frame) => {
                    return Err(miette::miette!(
                        "Chrome closed the CDP WebSocket while waiting for {method}: {frame:?}"
                    ));
                }
                Message::Binary(_) => {
                    return Err(miette::miette!(
                        "Chrome sent an unexpected binary CDP message while waiting for {method}"
                    ));
                }
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            }
        }
    }
}

fn decode_node_id(value: Option<&Value>, method: &str) -> miette::Result<NodeId> {
    let value = value.ok_or_else(|| miette::miette!("Chrome {method} response omitted nodeId"))?;
    serde_json::from_value::<NonZeroU32>(value.clone())
        .map(NodeId)
        .map_err(|err| {
            miette::miette!(
                "Chrome {method} response has no matching node or an invalid nodeId: {err}"
            )
        })
}

fn decode_platform_fonts(result: Value) -> miette::Result<PlatformFontReport> {
    #[derive(Deserialize)]
    struct Report {
        fonts: Vec<PlatformFontUsage>,
    }
    let report: Report = serde_json::from_value(result).map_err(|err| {
        miette::miette!("Chrome CSS.getPlatformFontsForNode returned an invalid font report: {err}")
    })?;
    if report.fonts.is_empty() {
        return Err(miette::miette!(
            "Chrome reported no platform fonts for the node (no rendered text in its subtree)"
        ));
    }
    if report
        .fonts
        .iter()
        .any(|font| font.family_name.trim().is_empty())
    {
        return Err(miette::miette!(
            "Chrome CSS.getPlatformFontsForNode returned an invalid font report: empty familyName"
        ));
    }
    Ok(PlatformFontReport(report.fonts))
}

#[derive(Debug)]
enum CdpEvaluationError {
    JavaScriptException(Value),
    MissingResult,
    MissingValue,
    UnserializableValue(Value),
    WrongType(String),
}

impl fmt::Display for CdpEvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::JavaScriptException(details) => write!(
                formatter,
                "Chrome Runtime.evaluate raised a JavaScript exception: {details}"
            ),
            Self::MissingResult => write!(
                formatter,
                "Chrome Runtime.evaluate response omitted its result object"
            ),
            Self::MissingValue => write!(
                formatter,
                "Chrome Runtime.evaluate response omitted its JSON value"
            ),
            Self::UnserializableValue(value) => write!(
                formatter,
                "Chrome Runtime.evaluate returned a non-JSON unserializableValue: {value}"
            ),
            Self::WrongType(details) => write!(
                formatter,
                "Chrome Runtime.evaluate returned a value of the wrong type: {details}"
            ),
        }
    }
}

impl std::error::Error for CdpEvaluationError {}
impl miette::Diagnostic for CdpEvaluationError {}

fn decode_evaluation<T: DeserializeOwned>(result: &Value) -> miette::Result<T> {
    if let Some(details) = result.get("exceptionDetails") {
        return Err(miette::Report::new(
            CdpEvaluationError::JavaScriptException(details.clone()),
        ));
    }
    let remote = result
        .get("result")
        .filter(|value| value.is_object())
        .ok_or_else(|| miette::Report::new(CdpEvaluationError::MissingResult))?;
    if let Some(value) = remote.get("unserializableValue") {
        return Err(miette::Report::new(
            CdpEvaluationError::UnserializableValue(value.clone()),
        ));
    }
    let value = match remote.get("value") {
        Some(value) => value.clone(),
        None if remote.get("type").and_then(Value::as_str) == Some("object")
            && remote.get("subtype").and_then(Value::as_str) == Some("null") =>
        {
            Value::Null
        }
        None => return Err(miette::Report::new(CdpEvaluationError::MissingValue)),
    };
    let json_type = match &value {
        Value::Null | Value::Array(_) | Value::Object(_) => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
    };
    if remote.get("type").and_then(Value::as_str) != Some(json_type) {
        return Err(miette::Report::new(CdpEvaluationError::WrongType(format!(
            "RemoteObject type {:?} does not match JSON {json_type}",
            remote.get("type")
        ))));
    }
    serde_json::from_value(value)
        .map_err(|err| miette::Report::new(CdpEvaluationError::WrongType(err.to_string())))
}

enum AttributePurpose {
    Readiness,
    Status,
}

fn decode_attribute_evaluation(
    result: &Value,
    label: &str,
    purpose: AttributePurpose,
) -> miette::Result<Option<String>> {
    decode_evaluation(result).map_err(|err| {
        let Some(evaluation_error) = err.downcast_ref::<CdpEvaluationError>() else {
            return err;
        };
        let (failure, value_label) = match purpose {
            AttributePurpose::Readiness => (
                format!("Chrome failed to evaluate {label} readiness"),
                format!("{label} readiness value"),
            ),
            AttributePurpose::Status => (
                format!("Chrome failed to read {label} status"),
                format!("{label} status"),
            ),
        };
        match evaluation_error {
            CdpEvaluationError::JavaScriptException(details) => {
                miette::miette!("{failure}: {details}")
            }
            CdpEvaluationError::MissingValue => {
                miette::miette!("Chrome Runtime.evaluate response omitted the {value_label}")
            }
            CdpEvaluationError::WrongType(_) => {
                let value = result
                    .pointer("/result/value")
                    .map(Value::to_string)
                    .unwrap_or_else(|| err.to_string());
                miette::miette!("Chrome returned unexpected {value_label}: {value}")
            }
            CdpEvaluationError::UnserializableValue(_) => {
                miette::miette!("Chrome returned unexpected {value_label}: {err}")
            }
            CdpEvaluationError::MissingResult => err,
        }
    })
}

fn validate_status_evaluation(result: &Value, label: &str) -> miette::Result<()> {
    match decode_attribute_evaluation(result, label, AttributePurpose::Status)? {
        Some(message) => Err(miette::miette!("{label} failed: {message}")),
        None => Ok(()),
    }
}

fn decode_png_capture(result: &Value) -> miette::Result<CapturedPng> {
    let encoded = result.get("data").and_then(Value::as_str).ok_or_else(|| {
        miette::miette!("Chrome Page.captureScreenshot response omitted base64 PNG data")
    })?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|err| miette::miette!("Chrome returned invalid base64 PNG data: {err}"))?;
    if png.is_empty() {
        return Err(miette::miette!(
            "Chrome Page.captureScreenshot returned an empty PNG"
        ));
    }
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(miette::miette!(
            "Chrome Page.captureScreenshot returned data with an invalid PNG signature"
        ));
    }
    Ok(CapturedPng(png))
}

pub fn wait_for_pdf_flattening(client: &mut CdpClient, deadline: Instant) -> miette::Result<()> {
    wait_for_pdf_flattening_with(deadline, |attempt_deadline| {
        client.pdf_flattening_ready(attempt_deadline)
    })
}

fn wait_for_pdf_flattening_with(
    deadline: Instant,
    readiness: impl FnMut(Instant) -> miette::Result<bool>,
) -> miette::Result<()> {
    wait_for_readiness_with(
        deadline,
        "PDF flattening",
        "data-peitho-pdf-flattened",
        readiness,
    )
}

fn wait_for_og_ready(client: &mut CdpClient, deadline: Instant) -> miette::Result<()> {
    wait_for_og_ready_with(deadline, |attempt_deadline| {
        client.attribute_ready(OG_READY_EXPRESSION, "OG capture", attempt_deadline)
    })
}

fn wait_for_og_ready_with(
    deadline: Instant,
    readiness: impl FnMut(Instant) -> miette::Result<bool>,
) -> miette::Result<()> {
    wait_for_readiness_with(deadline, "OG capture", "data-peitho-og-ready", readiness)
}

fn wait_for_readiness_with(
    deadline: Instant,
    label: &str,
    attribute: &str,
    mut readiness: impl FnMut(Instant) -> miette::Result<bool>,
) -> miette::Result<()> {
    loop {
        match readiness(deadline) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(err) if is_transient_navigation_context_error(&err) => {}
            Err(err) => return Err(err),
        }
        sleep_for_poll(
            deadline,
            &format!("waiting for {label} readiness attribute {attribute}"),
        )
        .map_err(|_| {
            miette::miette!(
                help = format!(
                    "{label} readiness must appear in {attribute} before the export deadline"
                ),
                "timed out waiting for {label} readiness attribute {attribute}"
            )
        })?;
    }
}

#[derive(Debug)]
struct CdpProtocolError {
    code: Option<i64>,
    message: String,
}

impl fmt::Display for CdpProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(formatter, "Chrome CDP error {code}: {}", self.message),
            None => write!(formatter, "Chrome CDP error: {}", self.message),
        }
    }
}

impl std::error::Error for CdpProtocolError {}
impl miette::Diagnostic for CdpProtocolError {}

fn is_transient_navigation_context_error(err: &miette::Error) -> bool {
    let Some(protocol_error) = err.downcast_ref::<CdpProtocolError>() else {
        return false;
    };
    if protocol_error.code != Some(-32000) {
        return false;
    }

    // Chrome uses exactly these protocol messages while Page.navigate replaces
    // about:blank's default execution context with the PDF document's context.
    // Only that commit-window race is retryable; Runtime.exceptionDetails and
    // unrelated protocol failures remain fatal.
    [
        "Execution context was destroyed",
        "Cannot find default execution context",
    ]
    .iter()
    .any(|message| protocol_error.message.contains(message))
}

fn correlate_cdp_response(
    message: &str,
    expected_id: u64,
    network: Option<&mut NetworkActivity>,
) -> miette::Result<Option<Value>> {
    let value: Value = serde_json::from_str(message)
        .map_err(|err| miette::miette!("Chrome sent invalid CDP JSON: {err}"))?;
    let Some(id) = value.get("id").and_then(Value::as_u64) else {
        if let Some(network) = network {
            network.record(&value, Instant::now());
        }
        return Ok(None);
    };
    if id != expected_id {
        return Ok(None);
    }
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown CDP protocol error")
            .to_owned();
        let code = error.get("code").and_then(Value::as_i64);
        return Err(miette::Report::new(CdpProtocolError { code, message }));
    }
    value.get("result").cloned().map(Some).ok_or_else(|| {
        miette::miette!("Chrome CDP response {expected_id} omitted result and error")
    })
}

fn configure_stream_deadline(
    stream: &TcpStream,
    deadline: Instant,
    operation: &str,
) -> miette::Result<()> {
    let timeout = remaining(deadline, operation)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|err| miette::miette!("failed to set Chrome socket read timeout: {err}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|err| miette::miette!("failed to set Chrome socket write timeout: {err}"))?;
    Ok(())
}

fn remaining(deadline: Instant, operation: &str) -> miette::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| miette::Report::new(CdpTimeout(format!("timed out {operation}"))))
}

fn sleep_for_poll(deadline: Instant, operation: &str) -> miette::Result<()> {
    let remaining = remaining(deadline, operation)?;
    thread::sleep(POLL_INTERVAL.min(remaining));
    Ok(())
}

fn is_timeout(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

#[derive(Debug)]
struct CdpTimeout(String);

impl fmt::Display for CdpTimeout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CdpTimeout {}
impl miette::Diagnostic for CdpTimeout {}

fn websocket_error(method: &str, err: tungstenite::Error) -> miette::Error {
    match &err {
        tungstenite::Error::Io(io_err) if is_timeout(io_err) => miette::Report::new(CdpTimeout(
            format!("timed out waiting for Chrome CDP method {method}"),
        )),
        _ => miette::miette!("Chrome CDP method {method} failed: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_observer_sees_each_request_and_final_bounds_without_changing_commands() {
        let normal =
            json!({"bounds":{"left":0,"top":0,"width":800,"height":600,"windowState":"normal"}});
        let fullscreen = json!({"bounds":{"left":1200,"top":0,"width":1200,"height":900,"windowState":"fullscreen"}});
        let mut retry = CdpStep::result(
            "Browser.getWindowBounds",
            json!({"windowId":7}),
            normal.clone(),
        );
        retry.delay = FULLSCREEN_RETRY_INTERVAL + POLL_INTERVAL;
        let mut stable = CdpStep::result(
            "Browser.getWindowBounds",
            json!({"windowId":7}),
            fullscreen.clone(),
        );
        stable.delay = FULLSCREEN_STABLE + POLL_INTERVAL;
        let request = || {
            CdpStep::result(
                "Browser.setWindowBounds",
                json!({"windowId":7,"bounds":{"windowState":"fullscreen"}}),
                json!({}),
            )
        };
        let position = || {
            CdpStep::result(
                "Browser.setWindowBounds",
                json!({"windowId":7,"bounds":{"left":1200,"top":0,"windowState":"normal"}}),
                json!({}),
            )
        };
        with_cdp_peer(
            vec![
                CdpStep::result(
                    "Browser.getWindowForTarget",
                    json!({}),
                    json!({"windowId":7}),
                ),
                CdpStep::result(
                    "Browser.getWindowBounds",
                    json!({"windowId":7}),
                    normal.clone(),
                ),
                position(),
                request(),
                retry,
                position(),
                request(),
                CdpStep::result(
                    "Browser.getWindowBounds",
                    json!({"windowId":7}),
                    fullscreen.clone(),
                ),
                stable,
            ],
            |client, deadline| {
                let mut events = Vec::new();
                client
                    .fullscreen_window(Some((1200, 0)), deadline, &mut |stage, fields| {
                        events.push((stage.to_owned(), fields))
                    })
                    .unwrap();
                assert_eq!(
                    events,
                    vec![
                        ("request".into(), normal.clone()),
                        ("request".into(), normal),
                        ("done".into(), fullscreen)
                    ]
                );
            },
        );
    }

    #[test]
    fn shared_evaluation_errors_do_not_add_export_help() {
        let details = json!({"exception": {"className": "ExportPageUnsettledError", "description":
            "Error: ExportPageUnsettledError: page was still changing when the 20 second readiness budget plus 500ms quiet period ended; observed 41 DOM changes during the last 20500ms; last change 0ms ago at slide 'intro' <p>\n    at measureExport (export-measure.js:1:1)"
        }});
        let error = decode_evaluation::<String>(&json!({"exceptionDetails": details})).unwrap_err();
        assert!(error.help().is_none());
        assert!(error.to_string().contains("slide 'intro' <p>"));

        for description in [
            "Error: unrelated page failure",
            "Error: a script mentioned ExportPageUnsettledError: in its own message",
            "Error: ordinary failure\n    at ExportPageUnsettledError:1:1",
        ] {
            let error = decode_evaluation::<String>(&json!({"exceptionDetails": {
                "exception": {"description": description}
            }}))
            .unwrap_err();
            assert!(error.help().is_none(), "{description}");
        }
    }

    #[test]
    fn export_font_probe_preserves_language_and_waits_for_failed_faces() {
        use peitho_core::export::measured::{
            capture::{FontProbe, FontProbeId, FontScript},
            measure::MeasurementLocation,
        };
        let probe = FontProbe {
            id: FontProbeId {
                css_family: "Brand, sans-serif".into(),
                script: FontScript::EastAsian,
                variant: Default::default(),
                location: MeasurementLocation::PageNumber {
                    key: "zh".into(),
                    step: 1,
                },
            },
            characters: "漢".into(),
            character_count: 1,
        };
        let expression = export_measure::font_probe_expression(&probe);
        assert!(!expression.contains("all:"), "{expression}");
        assert!(expression.contains("setProperty('font',"), "{expression}");
        for declaration in [
            "display: block !important",
            "visibility: visible !important",
            "content-visibility: visible !important",
            "opacity: 1 !important",
        ] {
            assert!(expression.contains(declaration), "{expression}");
        }
        let validation = expression
            .find("if (!node.style.font)")
            .expect("reject an invalid font shorthand");
        assert!(expression.find("setProperty('font',").unwrap() < validation);
        assert!(validation < expression.find("document.body.append(node)").unwrap());
        assert!(
            expression.contains("normal 400 32px Brand, sans-serif"),
            "{expression}"
        );
        assert!(expression.contains("document.body.append(node)"));
        assert!(expression.contains("closest('[lang]')"));
        assert!(expression.contains("catch"));
        assert!(expression.contains("await document.fonts.ready"));
        assert!(
            !expression.contains("node.remove()"),
            "Rust owns probe removal"
        );
    }

    #[test]
    fn export_font_probes_query_exact_text_subtrees_and_preserve_custom() {
        use peitho_core::export::measured::{
            capture::{CaptureOperation, FontScript},
            measure::{validate_measurement, FontResolvedContent, MeasuredContent},
        };
        let deck = export_executor_test_deck_from(
            "# Abz日本語\n",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        );
        let mut measured = export_executor_test_measurement();
        measured.pages[0].key = deck.slides()[0].key().as_str().into();
        measured.pages[0].root_style.style.font_family = "Missing, Custom, sans-serif".into();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[0].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].runs[0].text = "Abz日本語".into();
        paragraphs[0].runs[0].style.font_family = "Missing, Custom, sans-serif".into();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut steps = export_executor_start_steps();
        let mut scripts = Vec::new();
        for operation in plan.operations() {
            steps.push(export_status_step(None));
            match operation {
                CaptureOperation::Probe(probe) => {
                    let (text, family, custom) = match probe.id.script {
                        FontScript::Latin => ("Abz", "Actual Latin", true),
                        FontScript::EastAsian => ("日本語", "Actual Japanese", false),
                    };
                    scripts.push(probe.id.script);
                    assert_eq!(probe.characters, text);
                    let expression = export_measure::font_probe_expression(probe);
                    assert!(expression.contains(&format!(
                        "node.textContent = {}",
                        serde_json::to_string(&probe.characters).unwrap()
                    )));
                    assert!(expression.contains("position: fixed"));
                    steps.extend([
                        CdpStep::evaluation(&expression, json!({"result":{"result":{"type":"boolean","value":true}}})),
                        CdpStep::result("DOM.querySelector", json!({"nodeId":1,"selector":export_measure::FONT_PROBE_SELECTOR}), json!({"nodeId":2})),
                        CdpStep::result("CSS.getPlatformFontsForNode", json!({"nodeId":2}), json!({"fonts":[{"familyName":family,"isCustomFont":custom,"glyphCount":3}]})),
                        CdpStep::evaluation(export_measure::REMOVE_FONT_PROBE, json!({"result":{"result":{"type":"object","subtype":"null","value":null}}})),
                    ]);
                }
                CaptureOperation::Background(background) => {
                    let identity = serde_json::to_string(&background.id).unwrap();
                    let mut png = Vec::new();
                    {
                        let encoder = png::Encoder::new(&mut png, 1280, 720);
                        let mut writer = encoder.write_header().unwrap();
                        writer.write_image_data(&vec![0; 1280 * 720]).unwrap();
                    }
                    steps.extend([
                        CdpStep::evaluation(&format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"), json!({"result":{"result":{"type":"string","value":json!({"key":background.id.key,"step":0,"clip":{"x":0,"y":0,"width":1280,"height":720},"diagnostics":[]}).to_string()}}})),
                    ]);
                    steps.extend(export_background_screenshot_steps(
                        ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap(),
                        &png,
                        Some(&png),
                    ));
                }
                CaptureOperation::Raster(_) => panic!("text fixture"),
            }
            steps.push(export_status_step(None));
        }
        assert_eq!(scripts, [FontScript::Latin, FontScript::EastAsian]);
        steps.extend(export_executor_discard_steps());
        with_cdp_peer(steps, |client, _| {
            let captured = execute_export_capture(
                client,
                plan,
                Duration::from_secs(5),
                BackgroundCaptureMode::ProbeThenCapture,
            )
            .unwrap();
            let fragment = captured
                .measurement()
                .pages()
                .next()
                .unwrap()
                .slots()
                .next()
                .unwrap()
                .fragments()
                .next()
                .unwrap();
            let FontResolvedContent::Text(text) = fragment.content() else {
                panic!("text fixture")
            };
            let resolution = text
                .paragraphs()
                .next()
                .unwrap()
                .runs()
                .next()
                .unwrap()
                .font();
            assert_eq!(resolution.latin.family().as_str(), "Actual Latin");
            assert!(resolution.latin.is_custom());
            let east_asian = resolution.east_asian.as_ref().unwrap();
            assert_eq!(east_asian.family().as_str(), "Actual Japanese");
            assert!(!east_asian.is_custom());
        });
    }

    #[test]
    fn export_font_probe_failure_always_uses_one_rust_cleanup() {
        use peitho_core::export::measured::{
            capture::CaptureOperation,
            measure::{validate_measurement, MeasuredContent},
        };
        let deck = export_executor_test_deck_from(
            "# Intro\n\n::: {reveal}\n\nText\n\n:::\n",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        );
        let mut measured = export_executor_test_measurement();
        measured.pages[0].key = "intro".into();
        measured.pages[0].step = 1;
        measured.pages[0].root_style.style.bold = true;
        measured.pages[0].root_style.style.italic = true;
        let mut body = measured.pages[0].slots[0].clone();
        body.name = "body".into();
        body.fragments[0].id = "body:0".into();
        measured.pages[0].slots.push(body);
        for slot in &mut measured.pages[0].slots {
            for fragment in &mut slot.fragments {
                let MeasuredContent::Text { paragraphs, .. } = &mut fragment.content else {
                    panic!("text fixture")
                };
                for run in &mut paragraphs[0].runs {
                    run.style.bold = true;
                    run.style.italic = true;
                }
            }
        }
        // Raw typeface validation belongs to core when the plan completes.
        // Exercise failures owned by the probe's CDP transport here instead.
        for failure in ["creation", "platform fonts", "malformed report"] {
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measured).unwrap(),
                2.0,
            )
            .unwrap();
            let probe = plan
                .operations()
                .find_map(|operation| match operation {
                    CaptureOperation::Probe(probe) => Some(probe),
                    _ => None,
                })
                .unwrap();
            let mut steps = export_executor_start_steps();
            steps.push(export_status_step(None));
            steps.push(CdpStep::evaluation(
                &export_measure::font_probe_expression(probe),
                if failure == "creation" {
                    json!({"result":{"exceptionDetails":{"text":"probe creation failed"}}})
                } else {
                    json!({"result":{"result":{"type":"boolean","value":true}}})
                },
            ));
            if failure != "creation" {
                steps.extend([
                    CdpStep::result(
                        "DOM.querySelector",
                        json!({"nodeId":1,"selector":export_measure::FONT_PROBE_SELECTOR}),
                        json!({"nodeId":2}),
                    ),
                    CdpStep::result(
                        "CSS.getPlatformFontsForNode",
                        json!({"nodeId":2}),
                        if failure == "malformed report" {
                            json!({"fonts":[{"familyName":"Actual","isCustomFont":false}]})
                        } else {
                            json!({"fonts":[]})
                        },
                    ),
                ]);
            }
            steps.push(CdpStep::evaluation(
                export_measure::REMOVE_FONT_PROBE,
                json!({"result":{"result":{"type":"object","subtype":"null","value":null}}}),
            ));
            assert_eq!(
                steps
                    .iter()
                    .filter(|step| step.params["expression"] == export_measure::REMOVE_FONT_PROBE)
                    .count(),
                1
            );
            steps.extend(export_executor_discard_steps());
            assert_eq!(
                steps
                    .iter()
                    .filter(|step| step.method == "Page.navigate"
                        && step.params["url"] == "about:blank")
                    .count(),
                1
            );
            assert!(!steps
                .iter()
                .any(|step| step.method == "Page.captureScreenshot"));
            with_cdp_peer(steps, |client, _| {
                let error = execute_export_capture(
                    client,
                    plan,
                    Duration::from_secs(5),
                    BackgroundCaptureMode::ProbeThenCapture,
                )
                .unwrap_err();
                let message = error.to_string();
                assert!(
                    message.contains(match failure {
                        "creation" => "probe creation failed",
                        "malformed report" => "invalid font report: missing field `glyphCount`",
                        _ => "no platform fonts",
                    }),
                    "{message}"
                );
                assert!(!message.contains("disappeared"), "{message}");
                assert!(
                    !message.contains("removing the export measurement font probe"),
                    "{message}"
                );
                for context in ["Brand, sans-serif", "Latin", "italic 700"] {
                    assert!(message.contains(context), "{message}");
                }
                assert_eq!(
                    message.matches("slide 'intro' step 1").count(),
                    1,
                    "{message}"
                );
            });
        }
    }

    // The image resolver's required callback returns the core BuildError type.
    #[allow(clippy::result_large_err)]
    fn export_executor_test_deck() -> peitho_core::Deck<peitho_core::Rendered> {
        export_executor_test_deck_from(
            "# Title\n",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
    }

    #[allow(clippy::result_large_err)]
    fn export_executor_test_deck_from(
        source: &str,
        layout_source: &str,
    ) -> peitho_core::Deck<peitho_core::Rendered> {
        use peitho_core::{
            code_images::{EmbedRenderParams, EmbedRenderer, OEmbedFetcher, SvgRunner},
            domain::CodeImageCommand,
        };
        struct Unused;
        impl SvgRunner for Unused {
            fn run(&self, _: &CodeImageCommand, _: &str) -> peitho_core::Result<Vec<u8>> {
                unreachable!()
            }
        }
        impl EmbedRenderer for Unused {
            fn render(&self, _: &str, _: EmbedRenderParams) -> peitho_core::Result<Vec<u8>> {
                unreachable!()
            }
        }
        impl OEmbedFetcher for Unused {
            fn fetch(&self, _: &str) -> peitho_core::Result<String> {
                unreachable!()
            }
            fn fetch_discovery_page(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
                unreachable!()
            }
            fn fetch_discovered_oembed(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
                unreachable!()
            }
            fn fetch_thumbnail(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
                unreachable!()
            }
        }
        let highlighter = peitho_core::highlight::Highlighter::defaults();
        let temp = tempfile::tempdir().unwrap();
        let parsed = peitho_core::parse_deck_and_transform(
            source,
            peitho_core::parse_frontmatter(source).unwrap(),
            &highlighter,
            peitho_core::Audience::Public,
            &Unused,
            &Unused,
            &Unused,
            &temp.path().join("code"),
            &temp.path().join("embeds"),
        )
        .unwrap();
        let layout = peitho_core::parse_layout("test", layout_source).unwrap();
        let checked =
            peitho_core::check_deck(peitho_core::map_by_convention(parsed, &layout).unwrap())
                .unwrap();
        let (resolved, _) = peitho_core::resolve_image_paths(checked, |_| unreachable!()).unwrap();
        peitho_core::render_deck(
            resolved,
            &highlighter,
            peitho_core::ThemeCss::new(String::new()),
            peitho_core::EditAnnotations::Off,
            &peitho_core::LayoutAssets::default(),
        )
        .unwrap()
    }

    fn export_executor_test_measurement(
    ) -> peitho_core::export::measured::measure::ExportMeasurement {
        serde_json::from_str(r#"{
            "canvas":{"w":1280,"h":720}, "pages":[{"key":"title","step":0,"pageNumber":null,"rootStyle":{
                "style":{"fontFamily":"Brand, sans-serif","sizePx":24,"color":{"r":0,"g":0,"b":0,"a":1},"bold":false,"italic":false,"underline":false,"strike":false,"letterSpacingPx":0,"baselineShift":"none","highlight":null},
                "linePitchPx":30,"align":"left"
            },"slots":[{
                "name":"title", "frame":{"x":0,"y":0,"w":600,"h":100}, "fragments":[{
                    "id":"title:0","rect":{"x":0,"y":0,"w":600,"h":100},"decorations":[],
                    "box":{"fill":null,"border":null,"radiusPx":0,"ownership":"shape"},
                    "content":{"kind":"text","textEndPx":32,"paragraphs":[{
                        "align":"left","softWrapped":false,"level":0,"list":null,"marginLeftPx":0,"marginRightPx":0,"spaceBeforePx":0,"linePitchPx":32,
                        "runs":[{"text":"Title","href":null,"breakBefore":0,"style":{
                            "fontFamily":"Brand, sans-serif","sizePx":24,"color":{"r":0,"g":0,"b":0,"a":1},
                            "bold":false,"italic":false,"underline":false,"strike":false,
                            "letterSpacingPx":0,"baselineShift":"none","highlight":null
                        }}]
                    }]}
                }]
            }]}]
        }"#).unwrap()
    }

    fn export_executor_raster_fixture() -> (
        peitho_core::Deck<peitho_core::Rendered>,
        peitho_core::export::measured::measure::ExportMeasurement,
    ) {
        use peitho_core::export::measured::measure::{MeasuredContent, TableRasterReason};
        let deck = export_executor_test_deck_from(
            "# Title\n\n| Cell |\n| --- |\n| Value |\n",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        );
        let mut measured = export_executor_test_measurement();
        let mut body = measured.pages[0].slots[0].clone();
        body.name = "body".into();
        body.fragments[0].id = "body:0".into();
        body.fragments[0].content = MeasuredContent::Raster {
            reason: Some(peitho_core::export::measured::measure::RasterReason::Table(
                TableRasterReason::NonTilingCells,
            )),
        };
        measured.pages[0].slots.push(body);
        (deck, measured)
    }

    fn export_executor_start_steps() -> Vec<CdpStep> {
        vec![
            CdpStep::result("DOM.enable", json!({}), json!({})),
            CdpStep::result("CSS.enable", json!({}), json!({})),
            CdpStep::result("DOM.getDocument", json!({}), json!({"root":{"nodeId":1}})),
        ]
    }

    fn export_executor_discard_steps() -> Vec<CdpStep> {
        vec![
            CdpStep::result(
                "Page.navigate",
                json!({"url":"about:blank"}),
                json!({"frameId":"discarded"}),
            ),
            CdpStep::attribute(
                "location.href === 'about:blank' && document.readyState === 'complete' ? '' : null",
                json!({"result":{"result":{"type":"string","value":""}}}),
            ),
        ]
    }

    fn export_status_step(error: Option<&str>) -> CdpStep {
        CdpStep::attribute(
            export_measure::ERROR_EXPRESSION,
            match error {
                Some(error) => json!({"result":{"exceptionDetails":{"text":error}}}),
                None => {
                    json!({"result":{"result":{"type":"object","subtype":"null","value":null}}})
                }
            },
        )
    }

    fn export_successful_operation_steps(
        operation: peitho_core::export::measured::capture::CaptureOperation<'_>,
    ) -> Vec<CdpStep> {
        use peitho_core::export::measured::capture::CaptureOperation;
        let mut steps = vec![export_status_step(None)];
        let null = json!({"result":{"result":{"type":"object","subtype":"null","value":null}}});
        match operation {
            CaptureOperation::Probe(probe) => steps.extend([
                CdpStep::evaluation(
                    &export_measure::font_probe_expression(probe),
                    json!({"result":{"result":{"type":"boolean","value":true}}}),
                ),
                CdpStep::result(
                    "DOM.querySelector",
                    json!({"nodeId":1,"selector":export_measure::FONT_PROBE_SELECTOR}),
                    json!({"nodeId":2}),
                ),
                CdpStep::result(
                    "CSS.getPlatformFontsForNode",
                    json!({"nodeId":2}),
                    json!({"fonts":[{"familyName":"Actual","isCustomFont":false,"glyphCount":5}]}),
                ),
                CdpStep::evaluation(export_measure::REMOVE_FONT_PROBE, null),
            ]),
            CaptureOperation::Raster(_) | CaptureOperation::Background(_) => {
                let (expression, preparation, width, height) = match operation {
                    CaptureOperation::Raster(raster) => {
                        let identity = serde_json::to_string(&raster.id).unwrap();
                        (
                            format!("document[Symbol.for('peitho.export.measure')].isolateRaster({identity})"),
                            json!({"key":"title","step":0,"fragment":"body:0","clip":{"x":0,"y":0,"width":600,"height":100},"rect":{"x":0,"y":0,"width":600,"height":100},"overflow":[]}),
                            600, 100,
                        )
                    }
                    CaptureOperation::Background(background) => {
                        let identity = serde_json::to_string(&background.id).unwrap();
                        (
                            format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"),
                            json!({"key":"title","step":0,"clip":{"x":0,"y":0,"width":1280,"height":720},"diagnostics":[]}),
                            1280, 720,
                        )
                    }
                    CaptureOperation::Probe(_) => unreachable!(),
                };
                steps.push(CdpStep::evaluation(
                    &expression,
                    json!({"result":{"result":{"type":"string","value":preparation.to_string()}}}),
                ));
                let raster = matches!(operation, CaptureOperation::Raster(_));
                if raster {
                    steps.push(CdpStep::result(
                        "Emulation.setDefaultBackgroundColorOverride",
                        json!({"color":{"r":0,"g":0,"b":0,"a":0}}),
                        json!({}),
                    ));
                }
                let mut png = Vec::new();
                {
                    let mut writer = png::Encoder::new(&mut png, width, height)
                        .write_header()
                        .unwrap();
                    writer
                        .write_image_data(&vec![0; (width * height) as usize])
                        .unwrap();
                }
                let clip =
                    ScreenshotClip::new(0.0, 0.0, f64::from(width), f64::from(height)).unwrap();
                if raster {
                    steps.extend(CdpStep::viewport_capture(
                        PngCaptureRequest::new(clip),
                        json!({"data":base64::engine::general_purpose::STANDARD.encode(png)}),
                    ));
                } else {
                    steps.extend(export_background_screenshot_steps(clip, &png, Some(&png)));
                }
                if raster {
                    steps.extend([
                        CdpStep::evaluation(
                            "document[Symbol.for('peitho.export.measure')].restoreRaster()",
                            null,
                        ),
                        CdpStep::result(
                            "Emulation.setDefaultBackgroundColorOverride",
                            json!({}),
                            json!({}),
                        ),
                    ]);
                }
            }
        }
        steps.push(export_status_step(None));
        steps
    }

    fn export_background_screenshot_steps(
        clip: ScreenshotClip,
        probe: &[u8],
        default_capture: Option<&[u8]>,
    ) -> Vec<CdpStep> {
        let mut steps = CdpStep::viewport_capture(
            PngCaptureRequest::fast(clip),
            json!({"data":base64::engine::general_purpose::STANDARD.encode(probe)}),
        );
        if let Some(png) = default_capture {
            steps.extend(CdpStep::viewport_capture(
                PngCaptureRequest::new(clip),
                json!({"data":base64::engine::general_purpose::STANDARD.encode(png)}),
            ));
        }
        steps
    }

    #[test]
    fn export_executor_refreshes_timeout_for_each_operation() {
        use peitho_core::export::measured::measure::validate_measurement;
        let (deck, measured) = export_executor_raster_fixture();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let timeout = Duration::from_secs(3);
        let mut steps = export_executor_start_steps();
        assert_eq!(plan.operations().count(), 3);
        for operation in plan.operations() {
            let mut operation_steps = export_successful_operation_steps(operation);
            // Include both status checks in the operation's budget. Each
            // operation has 1.8 s for capture/decode beyond the 1.2 s delay;
            // three operations exceed the 3 s budget.
            operation_steps[0].delay = Duration::from_millis(600);
            let last = operation_steps.len() - 1;
            operation_steps[last].delay = Duration::from_millis(600);
            steps.extend(operation_steps);
        }
        steps.extend(export_executor_discard_steps());
        with_cdp_peer(steps, |client, _| {
            let started = Instant::now();
            let captured = execute_export_capture(
                client,
                plan,
                timeout,
                BackgroundCaptureMode::ProbeThenCapture,
            )
            .unwrap();
            assert_eq!(captured.measurement().pages().count(), 1);
            assert!(started.elapsed() > timeout);
        });
    }

    #[test]
    fn export_executor_refreshes_timeout_for_successful_discard() {
        use peitho_core::export::measured::measure::validate_measurement;
        let deck = export_executor_test_deck();
        let measured = export_executor_test_measurement();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let timeout = Duration::from_secs(10);
        let mut steps = export_executor_start_steps();
        for operation in plan.operations() {
            steps.extend(export_successful_operation_steps(operation));
        }
        // Spend at least 80% of the last operation's budget in its final
        // status check, leaving 2 s for capture/decode on a loaded runner.
        steps.last_mut().unwrap().delay = Duration::from_secs(8);
        let mut discard = export_executor_discard_steps();
        // Disposal needs more than that operation's remaining budget.
        discard[0].delay = Duration::from_secs(3);
        steps.extend(discard);
        with_cdp_peer(steps, |client, _| {
            let captured = execute_export_capture(
                client,
                plan,
                timeout,
                BackgroundCaptureMode::ProbeThenCapture,
            )
            .unwrap();
            assert_eq!(captured.measurement().pages().count(), 1);
        });
    }

    #[test]
    fn export_executor_operation_timeout_keeps_its_location_once() {
        use peitho_core::export::measured::{
            capture::CaptureOperation, measure::validate_measurement,
        };
        // A pending pre/post check, frame wait or restore must share the
        // operation's deadline, just like the font probe and screenshot.
        for (operation_index, pending_index) in [
            (0, 0),  // Font probe's precheck never answers.
            (0, 1),  // Font probe never answers.
            (0, 4),  // Font probe removal never answers.
            (0, 5),  // Font probe's postcheck never answers.
            (1, 3),  // Scroll for the raster capture never answers.
            (1, 4),  // Frame wait for the raster capture never answers.
            (1, 5),  // Raster screenshot never answers.
            (1, 6),  // Scroll restoration after the raster never answers.
            (1, 7),  // Raster isolation restoration never answers.
            (1, 8),  // Capture background reset never answers.
            (1, 9),  // Raster capture's postcheck never answers.
            (2, 2),  // Scroll for the fast background probe never answers.
            (2, 3),  // Frame wait for the fast background probe never answers.
            (2, 4),  // Fast background probe never answers.
            (2, 5),  // Scroll restoration after the probe never answers.
            (2, 6),  // Scroll for the default capture never answers.
            (2, 7),  // Frame wait for the default capture never answers.
            (2, 8),  // Default background capture never answers.
            (2, 9),  // Scroll restoration after the default capture never answers.
            (2, 10), // Background capture's postcheck never answers.
        ] {
            let (deck, measured) = export_executor_raster_fixture();
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measured).unwrap(),
                1.0,
            )
            .unwrap();
            let mut steps = export_executor_start_steps();
            let mut expected = None;
            for (index, operation) in plan.operations().enumerate() {
                let mut operation_steps = export_successful_operation_steps(operation);
                if index == operation_index {
                    if matches!((operation_index, pending_index), (1, 4) | (2, 3) | (2, 7)) {
                        assert_eq!(
                            operation_steps[pending_index].params["expression"],
                            export_measure::WAIT_CAPTURE_FRAME,
                        );
                    }
                    let location = match operation {
                        CaptureOperation::Probe(probe) => probe.id.location.clone(),
                        CaptureOperation::Raster(raster) => raster.location.clone(),
                        CaptureOperation::Background(background) => background.id.location(),
                    };
                    let context = match operation {
                        CaptureOperation::Probe(probe) => format!(
                            "font probe {:?} {:?} {}: ",
                            probe.id.css_family, probe.id.script, probe.id.variant,
                        ),
                        _ => String::new(),
                    };
                    let cleanup = match (operation_index, pending_index) {
                        (0, 4) => "removing the export measurement font probe: ",
                        (1, 6) | (2, 5) | (2, 9) => "restoring export capture scroll: ",
                        (1, 7) => "restoring raster isolation: ",
                        (1, 8) => "resetting the capture background: ",
                        // A pending frame wait exhausts the deadline, so no
                        // cleanup runs and the operation timeout stays plain.
                        _ => "",
                    };
                    expected = Some(format!(
                        "{location}: {context}{cleanup}timed out waiting for Chrome CDP method {}",
                        operation_steps[pending_index].method,
                    ));
                    operation_steps.truncate(pending_index + 1);
                    operation_steps[pending_index].response = None;
                    steps.extend(operation_steps);
                    break;
                }
                steps.extend(operation_steps);
            }
            with_cdp_peer(steps, |client, _| {
                // Earlier operations have seconds to finish. Only the selected
                // command never receives a response, independent of scheduling.
                let timeout = Duration::from_secs(2);
                let error = execute_export_capture(
                    client,
                    plan,
                    timeout,
                    BackgroundCaptureMode::ProbeThenCapture,
                )
                .unwrap_err();
                assert_eq!(error.to_string(), expected.unwrap());
            });
        }
    }

    #[test]
    fn export_executor_empty_background_reports_canvas_error_before_screenshot() {
        use peitho_core::export::measured::{
            capture::CaptureOperation,
            measure::{validate_measurement, InvalidMeasurement},
        };
        for (width, height) in [(960, 540), (1280, 0)] {
            let deck = export_executor_test_deck();
            let measured = export_executor_test_measurement();
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measured).unwrap(),
                1.0,
            )
            .unwrap();
            let mut steps = export_executor_start_steps();
            for operation in plan.operations() {
                if let CaptureOperation::Background(background) = operation {
                    let identity = serde_json::to_string(&background.id).unwrap();
                    steps.extend([
                        export_status_step(None),
                        CdpStep::evaluation(
                            &format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"),
                            json!({"result":{"result":{"type":"string","value":serde_json::to_string(&json!({
                                "key":"title", "step":0, "clip":{"x":0,"y":0,"width":width,"height":height}, "diagnostics":[]
                            })).unwrap()}}}),
                        ),
                    ]);
                } else {
                    steps.extend(export_successful_operation_steps(operation));
                }
            }
            steps.extend(export_executor_discard_steps());
            with_cdp_peer(steps, |client, _| {
                let error = execute_export_capture(
                    client,
                    plan,
                    Duration::from_secs(10),
                    BackgroundCaptureMode::ProbeThenCapture,
                )
                .unwrap_err();
                assert_eq!(
                    error.to_string(),
                    "slide 'title' step 0: background PNG clip differs from the logical canvas"
                );
                assert!(error
                    .help()
                    .unwrap()
                    .to_string()
                    .contains("height: var(--peitho-canvas-height)"));
                assert!(error
                    .chain()
                    .any(|source| source.is::<InvalidMeasurement>()));
            });
        }
    }

    #[test]
    fn export_executor_outside_viewport_is_located_and_never_captured() {
        use peitho_core::export::measured::{
            capture::CaptureOperation, measure::validate_measurement,
        };
        let deck = export_executor_test_deck();
        let measured = export_executor_test_measurement();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut steps = export_executor_start_steps();
        for operation in plan.operations() {
            let mut operation_steps = export_successful_operation_steps(operation);
            if matches!(operation, CaptureOperation::Background(_)) {
                // Keep status and preparation, then return a scrolled viewport
                // that cannot contain the full canvas. No screenshot follows.
                operation_steps.truncate(2);
                operation_steps.extend([
                    CdpStep::evaluation(
                        &export_measure::scroll_capture_expression(
                            ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap(),
                        ),
                        json!({"result": {"result": {"type": "object", "value": {
                            "x": 0, "y": 0, "width": 1280, "height": 719
                        }}}}),
                    ),
                    CdpStep::evaluation(
                        export_measure::RESTORE_CAPTURE_SCROLL,
                        json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
                    ),
                ]);
            }
            steps.extend(operation_steps);
        }
        steps.extend(export_executor_discard_steps());
        with_cdp_peer(steps, |client, _| {
            let error = execute_export_capture(
                client,
                plan,
                Duration::from_secs(5),
                BackgroundCaptureMode::ProbeThenCapture,
            )
            .unwrap_err();
            let message = error.to_string();
            assert_eq!(
                message.matches("slide 'title' step 0").count(),
                1,
                "{message}"
            );
            assert!(
                message.contains("outside the scrolled viewport"),
                "{message}"
            );
            let help = error
                .help()
                .expect("containment errors must expose theme help")
                .to_string();
            assert!(
                help.contains("each .peitho-slide exactly on its canvas-sized page"),
                "{help}"
            );
            assert!(help.contains("leave the document scrollable"), "{help}");
            assert!(help.contains("overflow on html or body"), "{help}");
            let rendered = format!("{error}\n  = help: {help}");
            assert_eq!(rendered.matches(&help).count(), 1);
        });
    }

    #[test]
    fn export_executor_fixture_has_one_probe_and_one_background() {
        use peitho_core::export::measured::{
            capture::CaptureOperation, measure::validate_measurement,
        };
        let deck = export_executor_test_deck();
        let measured = export_executor_test_measurement();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            2.0,
        )
        .unwrap();
        let phases = plan
            .operations()
            .map(|operation| match operation {
                CaptureOperation::Probe(_) => "probe",
                CaptureOperation::Background(_) => "background",
                CaptureOperation::Raster(_) => panic!("fixture has no rasters"),
            })
            .collect::<Vec<_>>();
        assert_eq!(phases, ["probe", "background"]);
        let (deck, measured) = export_executor_raster_fixture();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            2.0,
        )
        .unwrap();
        let phases = plan
            .operations()
            .map(|operation| match operation {
                CaptureOperation::Probe(_) => "probe",
                CaptureOperation::Raster(_) => "raster",
                CaptureOperation::Background(_) => "background",
            })
            .collect::<Vec<_>>();
        assert_eq!(phases, ["probe", "raster", "background"]);
    }

    #[test]
    fn export_status_check_keeps_its_evaluation_error_message() {
        let response = json!({"exceptionDetails":{"text":"status check failed"}});
        let error = validate_status_evaluation(&response, "export capture document").unwrap_err();
        assert!(error
            .to_string()
            .contains("failed to read export capture document status"));
        assert!(error.to_string().contains("status check failed"));
    }

    #[test]
    fn export_executor_prefixes_locations_once_and_keeps_plan_error_sources() {
        use peitho_core::export::measured::{
            capture::CaptureOperation,
            measure::{validate_measurement, InvalidMeasurement, MeasurementLocation},
        };
        for failure in [
            "probe",
            "background JSON",
            "background probe PNG",
            "background PNG",
            "plan",
            "raster JSON",
            "raster PNG",
            "status before",
            "status after",
        ] {
            let raster_failure = failure.starts_with("raster");
            let (deck, measured) = if raster_failure {
                export_executor_raster_fixture()
            } else {
                (
                    export_executor_test_deck(),
                    export_executor_test_measurement(),
                )
            };
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measured).unwrap(),
                2.0,
            )
            .unwrap();
            let mut steps = export_executor_start_steps();
            for operation in plan.operations() {
                steps.push(export_status_step(
                    (failure == "status before").then_some("status check failed"),
                ));
                if failure == "status before" {
                    break;
                }
                match operation {
                    CaptureOperation::Probe(probe) => {
                        steps.push(CdpStep::evaluation(&export_measure::font_probe_expression(probe), if failure == "probe" {
                            json!({"result":{"exceptionDetails":{"text":"probe creation failed"}}})
                        } else {
                            json!({"result":{"result":{"type":"boolean","value":true}}})
                        }));
                        if failure != "probe" {
                            steps.extend([
                                CdpStep::result("DOM.querySelector", json!({"nodeId":1,"selector":export_measure::FONT_PROBE_SELECTOR}), json!({"nodeId":2})),
                                CdpStep::result("CSS.getPlatformFontsForNode", json!({"nodeId":2}), json!({"fonts":[{"familyName":"Actual","isCustomFont":false,"glyphCount":5}]})),
                            ]);
                        }
                        steps.push(CdpStep::evaluation(export_measure::REMOVE_FONT_PROBE, json!({"result":{"result":{"type":"object","subtype":"null","value":null}}})));
                        if failure == "probe" {
                            break;
                        }
                    }
                    CaptureOperation::Raster(raster) => {
                        let identity = serde_json::to_string(&raster.id).unwrap();
                        let value = if failure == "raster JSON" {
                            "not JSON".into()
                        } else {
                            json!({"key":"title","step":0,"fragment":"body:0","clip":{"x":0,"y":0,"width":1,"height":1},"rect":{"x":0,"y":0,"width":600,"height":100},"overflow":[]}).to_string()
                        };
                        steps.push(CdpStep::evaluation(&format!("document[Symbol.for('peitho.export.measure')].isolateRaster({identity})"), json!({"result":{"result":{"type":"string","value":value}}})));
                        if failure == "raster JSON" {
                            break;
                        }
                        steps.push(CdpStep::result(
                            "Emulation.setDefaultBackgroundColorOverride",
                            json!({"color":{"r":0,"g":0,"b":0,"a":0}}),
                            json!({}),
                        ));
                        steps.extend(CdpStep::viewport_capture(
                            PngCaptureRequest::new(ScreenshotClip::new(0.0, 0.0, 1.0, 1.0).unwrap()),
                            json!({"data":base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n")}),
                        ));
                        steps.extend([
                            CdpStep::evaluation("document[Symbol.for('peitho.export.measure')].restoreRaster()", json!({"result":{"result":{"type":"object","subtype":"null","value":null}}})),
                            CdpStep::result("Emulation.setDefaultBackgroundColorOverride", json!({}), json!({})),
                        ]);
                        break;
                    }
                    CaptureOperation::Background(background) => {
                        let identity = serde_json::to_string(&background.id).unwrap();
                        let value = if failure == "background JSON" {
                            "not JSON".into()
                        } else {
                            json!({"key":"title","step":0,"clip":{"x":0,"y":0,"width":1280,"height":720},"diagnostics":[]}).to_string()
                        };
                        steps.push(CdpStep::evaluation(&format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"), json!({"result":{"result":{"type":"string","value":value}}})));
                        if failure == "background JSON" {
                            break;
                        }
                        let png = if failure == "background PNG" {
                            b"\x89PNG\r\n\x1a\n".to_vec()
                        } else {
                            test_png()
                        };
                        let probe = if failure == "background probe PNG" {
                            b"\x89PNG\r\n\x1a\n".to_vec()
                        } else {
                            test_png()
                        };
                        steps.extend(export_background_screenshot_steps(
                            ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap(),
                            &probe,
                            (failure != "background probe PNG").then_some(png.as_slice()),
                        ));
                        if matches!(failure, "background probe PNG" | "background PNG") {
                            break;
                        }
                    }
                }
                steps.push(export_status_step(
                    (failure == "status after").then_some("status check failed"),
                ));
                if failure == "status after" {
                    break;
                }
            }
            steps.extend(export_executor_discard_steps());
            with_cdp_peer(steps, |client, _| {
                let error = execute_export_capture(
                    client,
                    plan,
                    Duration::from_secs(5),
                    BackgroundCaptureMode::ProbeThenCapture,
                )
                .unwrap_err();
                let message = error.to_string();
                assert_eq!(
                    message.matches("slide 'title' step 0").count(),
                    1,
                    "{message}"
                );
                if raster_failure {
                    assert!(
                        message.contains("slot 'body', fragment 'body:0'"),
                        "{message}"
                    );
                }
                if failure == "plan" {
                    let source = error
                        .chain()
                        .find_map(|source| source.downcast_ref::<InvalidMeasurement>())
                        .unwrap();
                    assert_eq!(
                        source.location,
                        MeasurementLocation::Page {
                            key: "title".into(),
                            step: 0
                        }
                    );
                    assert!(source.message.contains("scale"), "{source}");
                } else {
                    assert!(
                        message.contains(match failure {
                            "probe" => "probe creation failed",
                            "background probe PNG" | "background PNG" | "raster PNG" =>
                                "invalid capture PNG",
                            "status before" | "status after" => "status check failed",
                            _ => "invalid export capture JSON",
                        }),
                        "{message}"
                    );
                    match failure {
                        "probe" | "status before" | "status after" => {
                            for context in ["Brand, sans-serif", "Latin", "normal 400"] {
                                assert!(message.contains(context), "{message}");
                            }
                            if failure == "probe" {
                                assert!(error
                                    .chain()
                                    .any(|source| source.is::<CdpEvaluationError>()));
                            }
                        }
                        "background probe PNG" | "background PNG" | "raster PNG" => {
                            assert!(error.chain().any(|source| {
                                source.is::<peitho_core::export::measured::capture::InvalidPng>()
                            }))
                        }
                        _ => assert!(error.chain().any(|source| source.is::<serde_json::Error>())),
                    }
                }
            });
        }
    }

    #[test]
    fn export_raster_canvas_transparency_is_explicit_and_resettable() {
        with_cdp_peer(
            vec![
                CdpStep::result(
                    "Emulation.setDefaultBackgroundColorOverride",
                    json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}}),
                    json!({}),
                ),
                CdpStep::result(
                    "Emulation.setDefaultBackgroundColorOverride",
                    json!({}),
                    json!({}),
                ),
            ],
            |client, deadline| {
                client
                    .set_transparent_capture_background(true, deadline)
                    .unwrap();
                client
                    .set_transparent_capture_background(false, deadline)
                    .unwrap();
            },
        );
    }

    pub(super) struct CdpStep {
        method: &'static str,
        params: Value,
        response: Option<Value>,
        delay: Duration,
    }

    impl CdpStep {
        pub(super) fn viewport_capture(request: PngCaptureRequest, result: Value) -> Vec<Self> {
            let clip = request.clip;
            vec![
                Self::evaluation(
                    &export_measure::scroll_capture_expression(clip),
                    json!({"result": {"result": {"type": "object", "value": {
                        "x": clip.x.floor(), "y": clip.y.floor(), "width": 1280, "height": 720
                    }}}}),
                ),
                Self::evaluation(
                    export_measure::WAIT_CAPTURE_FRAME,
                    json!({"result": {"result": {"type": "string", "value": "true"}}}),
                ),
                Self::result("Page.captureScreenshot", request.parameters(), result),
                Self::evaluation(
                    export_measure::RESTORE_CAPTURE_SCROLL,
                    json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
                ),
            ]
        }

        pub(super) fn error(method: &'static str, params: Value, message: &str) -> Self {
            Self {
                method,
                params,
                response: Some(json!({"error": {"code": -32000, "message": message}})),
                delay: Duration::ZERO,
            }
        }

        pub(super) fn result(method: &'static str, params: Value, result: Value) -> Self {
            Self {
                method,
                params,
                response: Some(json!({"result": result})),
                delay: Duration::ZERO,
            }
        }

        pub(super) fn evaluation(expression: &str, response: Value) -> Self {
            Self {
                method: "Runtime.evaluate",
                params: json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
                response: Some(response),
                delay: Duration::ZERO,
            }
        }

        fn attribute(expression: &str, response: Value) -> Self {
            Self {
                method: "Runtime.evaluate",
                params: json!({"expression": expression, "returnByValue": true}),
                response: Some(response),
                delay: Duration::ZERO,
            }
        }
    }

    pub(super) fn with_cdp_peer(
        steps: Vec<CdpStep>,
        exercise: impl FnOnce(&mut CdpClient, Instant),
    ) {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .expect("fake CDP peer must be able to bind localhost");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let deadline = Instant::now() + Duration::from_secs(5);
        let peer = thread::spawn(move || {
            let (stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        sleep_for_poll(deadline, "accepting fake CDP connection").unwrap();
                    }
                    Err(err) => panic!("failed to accept fake CDP connection: {err}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_nodelay(true).unwrap();
            configure_stream_deadline(&stream, deadline, "running fake CDP peer").unwrap();
            let mut socket =
                tungstenite::accept_with_config(stream, Some(cdp_websocket_config())).unwrap();
            for (index, step) in steps.into_iter().enumerate() {
                let wire_request = socket.read().unwrap().into_text().unwrap();
                let request: Value = serde_json::from_str(&wire_request).unwrap();
                assert_eq!(request["method"], step.method, "command {index}");
                assert_eq!(request["params"], step.params, "{} parameters", step.method);
                assert_eq!(
                    wire_request.as_str(),
                    json!({"id": request["id"], "method": step.method, "params": step.params})
                        .to_string(),
                    "{} wire JSON",
                    step.method
                );
                // Exercise the production correlation loop on every command.
                for unrelated in [
                    json!({"method": "Page.loadEventFired", "params": {}}),
                    json!({"id": 0, "result": {"ignored": true}}),
                ] {
                    socket
                        .send(Message::Text(unrelated.to_string().into()))
                        .unwrap();
                }
                let Some(mut response) = step.response else {
                    // A never-settling promise/capture must hit the client's
                    // deadline. The test drops the client before joining us.
                    assert!(
                        socket.read().is_err(),
                        "unexpected request while a response is pending"
                    );
                    return;
                };
                response["id"] = request["id"].clone();
                thread::sleep(step.delay);
                socket
                    .send(Message::Text(response.to_string().into()))
                    .unwrap();
            }
            assert!(socket.read().is_err(), "unexpected extra CDP request");
        });
        let client_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut client = CdpClient::connect(
                port,
                &format!("ws://localhost:{port}/devtools/page/probe"),
                deadline,
            )
            .unwrap();
            exercise(&mut client, deadline);
            // Dropping the client, including during unwinding, releases a
            // peer waiting for EOF before we join its thread.
        }));
        finish_cdp_peer(client_result, peer.join());
    }

    #[test]
    fn export_navigation_errors_name_the_workspace_and_preserve_pdf_and_og_text() {
        for (kind, expected) in [
            (
                "pdf",
                "Chrome failed to navigate to PDF workspace: navigation sentinel",
            ),
            (
                "pptx",
                "Chrome failed to navigate to PPTX workspace: navigation sentinel",
            ),
            (
                "og",
                "Chrome failed to navigate to OG capture page: navigation sentinel",
            ),
        ] {
            let mut steps = Vec::new();
            if kind == "og" {
                steps.extend([
                    CdpStep::result(
                        "Emulation.setDeviceMetricsOverride",
                        json!({"width":800,"height":600,"deviceScaleFactor":1,"mobile":false}),
                        json!({}),
                    ),
                    CdpStep::result("Page.enable", json!({}), json!({})),
                ]);
            }
            steps.push(CdpStep::result(
                "Page.navigate",
                json!({"url":"file:///workspace.html"}),
                json!({"errorText":"navigation sentinel"}),
            ));
            with_cdp_peer(steps, |client, deadline| {
                let error = match kind {
                    "pdf" => client
                        .page_navigate("file:///workspace.html", deadline)
                        .unwrap_err(),
                    "pptx" => client
                        .navigate_to("file:///workspace.html", "PPTX workspace", deadline)
                        .unwrap_err(),
                    _ => client
                        .capture_og_png("file:///workspace.html", 800, 600, deadline)
                        .unwrap_err(),
                };
                assert_eq!(error.to_string(), expected);
            });
        }
    }

    fn finish_cdp_peer(client_result: thread::Result<()>, peer_result: thread::Result<()>) {
        // A peer mismatch closes the socket and can cause a secondary client
        // panic. Preserve the original assertion payload instead of that
        // secondary error or JoinHandle::join's opaque Any wrapper.
        if let Err(payload) = peer_result {
            std::panic::resume_unwind(payload);
        }
        if let Err(payload) = client_result {
            std::panic::resume_unwind(payload);
        }
    }

    #[test]
    fn export_cdp_evaluation_and_clips_are_strict() {
        with_cdp_peer(
            vec![
                CdpStep::result("DOM.enable", json!({}), json!({})),
                CdpStep::result("CSS.enable", json!({}), json!({})),
                CdpStep::result("DOM.getDocument", json!({}), json!({"root": {"nodeId": 1}})),
                CdpStep::result(
                    "DOM.querySelector",
                    json!({"nodeId": 1, "selector": "#probe"}),
                    json!({"nodeId": 2}),
                ),
                CdpStep::result(
                    "CSS.getPlatformFontsForNode",
                    json!({"nodeId": 2}),
                    json!({"fonts": [
                        {"familyName": "Actual Latin", "postScriptName": "ActualLatin-Regular", "isCustomFont": false, "glyphCount": 3},
                        {"familyName": "Actual Fallback", "isCustomFont": true, "glyphCount": 2}
                    ]}),
                ),
                CdpStep::result(
                    "DOM.querySelector",
                    json!({"nodeId": 1, "selector": "#absent"}),
                    json!({"nodeId": 0}),
                ),
                CdpStep::result("DOM.getDocument", json!({}), json!({})),
                CdpStep::result(
                    "CSS.getPlatformFontsForNode",
                    json!({"nodeId": 2}),
                    json!({"fonts": []}),
                ),
                CdpStep::result(
                    "CSS.getPlatformFontsForNode",
                    json!({"nodeId": 2}),
                    json!({"fonts": [{"familyName": "Incomplete"}]}),
                ),
                CdpStep {
                    method: "CSS.getPlatformFontsForNode",
                    params: json!({"nodeId": 2}),
                    response: Some(
                        json!({"error": {"code": -32601, "message": "Method not found"}}),
                    ),
                    delay: Duration::ZERO,
                },
                CdpStep::result(
                    "Browser.getVersion",
                    json!({}),
                    json!({"product": "Chrome/158.0.1.2"}),
                ),
            ],
            |client, deadline| {
                client.dom_enable(deadline).unwrap();
                client.css_enable(deadline).unwrap();
                let root = client.dom_document(deadline).unwrap();
                let node = client.dom_query_selector(root, "#probe", deadline).unwrap();
                let report = client.platform_fonts_for_node(node, deadline).unwrap();
                assert_eq!(report.fonts().len(), 2);
                assert_eq!(report.fonts()[0].family_name, "Actual Latin");
                assert_eq!(
                    report.fonts()[0].post_script_name.as_deref(),
                    Some("ActualLatin-Regular")
                );
                assert!(!report.fonts()[0].is_custom_font);
                assert_eq!(report.fonts()[0].glyph_count, 3);
                assert_eq!(report.fonts()[1].family_name, "Actual Fallback");
                assert_eq!(report.fonts()[1].post_script_name, None);
                assert!(report.fonts()[1].is_custom_font);
                assert_eq!(report.fonts()[1].glyph_count, 2);
                assert!(client
                    .dom_query_selector(root, "#absent", deadline)
                    .unwrap_err()
                    .to_string()
                    .contains("#absent"));
                assert!(client
                    .dom_document(deadline)
                    .unwrap_err()
                    .to_string()
                    .contains("nodeId"));
                assert!(client
                    .platform_fonts_for_node(node, deadline)
                    .unwrap_err()
                    .to_string()
                    .contains("no platform fonts for the node"));
                assert!(client
                    .platform_fonts_for_node(node, deadline)
                    .unwrap_err()
                    .to_string()
                    .contains("invalid font report"));
                let err = client.platform_fonts_for_node(node, deadline).unwrap_err();
                assert!(err.downcast_ref::<CdpProtocolError>().is_some());
                assert_eq!(
                    client.browser_version(deadline).unwrap(),
                    "Chrome/158.0.1.2"
                );
            },
        );

        let expression = "(async () => ({answer: 42}))()";
        with_cdp_peer(
            vec![
                CdpStep::evaluation(
                    expression,
                    json!({"result": {"result": {"type": "object", "value": {"answer": 42}}}}),
                ),
                CdpStep::evaluation(
                    expression,
                    json!({"result": {"result": {"type": "object", "value": {"answer": 42}}}}),
                ),
            ],
            |client, deadline| {
                #[derive(Debug, Deserialize, PartialEq)]
                struct Measurement {
                    answer: u32,
                }
                assert_eq!(
                    client
                        .evaluate_json::<Measurement>(expression, deadline)
                        .unwrap(),
                    Measurement { answer: 42 }
                );
                assert_eq!(
                    client
                        .evaluate_json::<Measurement>(expression, deadline)
                        .unwrap(),
                    Measurement { answer: 42 }
                );
            },
        );

        let responses = invalid_evaluation_responses();
        let expected_messages = [
            "Uncaught probe failure",
            "Execution context was destroyed",
            "omitted its result object",
            "omitted its JSON value",
            "omitted its JSON value",
            "wrong type",
            "wrong type",
            "wrong type",
        ];
        assert_eq!(responses.len(), expected_messages.len());
        for (response, expected) in responses.into_iter().zip(expected_messages) {
            with_cdp_peer(
                vec![CdpStep::evaluation("probe()", json!({"result": response}))],
                |client, deadline| {
                    let err = client
                        .evaluate_json::<bool>("probe()", deadline)
                        .unwrap_err();
                    assert!(err.to_string().contains(expected), "{err}");
                },
            );
        }
        for (code, message) in [
            (-32000, "Permission denied"),
            (-32601, "Execution context was destroyed"),
        ] {
            with_cdp_peer(
                vec![CdpStep::evaluation(
                    "probe()",
                    json!({"error": {"code": code, "message": message}}),
                )],
                |client, deadline| {
                    let err = client
                        .evaluate_json::<Value>("probe()", deadline)
                        .unwrap_err();
                    assert!(err.downcast_ref::<CdpProtocolError>().is_some(), "{err}");
                    assert!(err.to_string().contains(message), "{err}");
                },
            );
        }

        let png = test_png();
        // The raw transport is private and used directly only by OG capture.
        // Export-document screenshots exercise the scrolling seam instead.
        let request = PngCaptureRequest::for_og(DeviceMetrics::new(800, 600, 2.0).unwrap());
        let capture_params = json!({"format": "png",
            "clip": {"x": 0, "y": 0, "width": 800, "height": 600, "scale": 1}});
        let mut steps = vec![
            CdpStep::result(
                "Emulation.setDeviceMetricsOverride",
                json!({"width": 800, "height": 600, "deviceScaleFactor": 2, "mobile": false}),
                json!({}),
            ),
            CdpStep::result(
                "Page.captureScreenshot",
                capture_params.clone(),
                json!({"data": base64::engine::general_purpose::STANDARD.encode(&png)}),
            ),
        ];
        steps.extend(
            [
                json!({}),
                json!({"data": 17}),
                json!({"data": "%%%"}),
                json!({"data": ""}),
                json!({"data": base64::engine::general_purpose::STANDARD.encode(b"not a PNG")}),
            ]
            .into_iter()
            .map(|response| {
                CdpStep::result("Page.captureScreenshot", capture_params.clone(), response)
            }),
        );
        with_cdp_peer(steps, |client, deadline| {
            client
                .set_device_metrics(DeviceMetrics::new(800, 600, 2.0).unwrap(), deadline)
                .unwrap();
            let capture: CapturedPng = client.page_capture_screenshot(request, deadline).unwrap();
            assert_eq!(capture.as_ref(), png);
            for expected in [
                "omitted base64 PNG data",
                "omitted base64 PNG data",
                "invalid base64 PNG data",
                "empty PNG",
                "invalid PNG signature",
            ] {
                let err = client
                    .page_capture_screenshot(request, deadline)
                    .unwrap_err();
                assert!(err.to_string().contains(expected), "{err}");
            }
            for err in [
                client
                    .evaluate_json::<Value>("never sent", Instant::now())
                    .unwrap_err(),
                client
                    .page_capture_screenshot(request, Instant::now())
                    .unwrap_err(),
                client
                    .set_device_metrics(DeviceMetrics::new(800, 600, 2.0).unwrap(), Instant::now())
                    .unwrap_err(),
            ] {
                assert!(err.to_string().contains("timed out"), "{err}");
            }
        });

        for (method, params) in [
            (
                "Runtime.evaluate",
                json!({"expression": "pendingPromise", "returnByValue": true, "awaitPromise": true}),
            ),
            ("Page.captureScreenshot", capture_params.clone()),
        ] {
            with_cdp_peer(
                vec![CdpStep {
                    method,
                    params,
                    response: None,
                    delay: Duration::ZERO,
                }],
                |client, _| {
                    let started = Instant::now();
                    let deadline = started + Duration::from_millis(100);
                    let err = if method == "Runtime.evaluate" {
                        client
                            .evaluate_json::<Value>("pendingPromise", deadline)
                            .unwrap_err()
                    } else {
                        client
                            .page_capture_screenshot(request, deadline)
                            .unwrap_err()
                    };
                    assert!(err.to_string().contains("timed out"), "{err}");
                    assert!(started.elapsed() < Duration::from_secs(2));
                },
            );
        }
        // Only readiness may retry a navigation race; its next read still
        // shares the original deadline if the response never arrives.
        with_cdp_peer(
            vec![
                CdpStep::attribute(
                    PDF_FLATTENED_EXPRESSION,
                    json!({"error": {"code": -32000, "message": "Execution context was destroyed"}}),
                ),
                CdpStep {
                    method: "Runtime.evaluate",
                    params: json!({"expression": PDF_FLATTENED_EXPRESSION, "returnByValue": true}),
                    response: None,
                    delay: Duration::ZERO,
                },
            ],
            |client, _| {
                let started = Instant::now();
                let err = wait_for_pdf_flattening(client, started + Duration::from_millis(250))
                    .unwrap_err();
                assert!(err.to_string().contains("timed out"), "{err}");
                assert!(started.elapsed() < Duration::from_secs(2));
            },
        );

        for (method, params) in [
            ("Page.captureScreenshot", capture_params),
            (
                "Emulation.setDeviceMetricsOverride",
                json!({"width": 800, "height": 600, "deviceScaleFactor": 2, "mobile": false}),
            ),
        ] {
            with_cdp_peer(
                vec![CdpStep {
                    method,
                    params,
                    response: Some(json!({"error": {"code": -32000, "message": "Capture failed"}})),
                    delay: Duration::ZERO,
                }],
                |client, deadline| {
                    let err = if method == "Page.captureScreenshot" {
                        client
                            .page_capture_screenshot(request, deadline)
                            .unwrap_err()
                    } else {
                        client
                            .set_device_metrics(
                                DeviceMetrics::new(800, 600, 2.0).unwrap(),
                                deadline,
                            )
                            .unwrap_err()
                    };
                    assert!(err.downcast_ref::<CdpProtocolError>().is_some(), "{err}");
                },
            );
        }
    }

    #[test]
    fn export_cdp_evaluation_modes_preserve_wire_shapes() {
        assert_eq!(
            EvaluationMode::Immediate
                .parameters("readStatus()")
                .to_string(),
            r#"{"expression":"readStatus()","returnByValue":true}"#
        );
        assert_eq!(
            EvaluationMode::AwaitPromise
                .parameters("measure()")
                .to_string(),
            r#"{"expression":"measure()","returnByValue":true,"awaitPromise":true}"#
        );
    }

    #[test]
    fn export_cdp_only_json_evaluations_await_promises_on_wire() {
        with_cdp_peer(
            vec![
                CdpStep::evaluation(
                    "Promise.resolve({answer: 42})",
                    json!({"result": {"result": {"type": "object", "value": {"answer": 42}}}}),
                ),
                CdpStep::attribute(
                    PDF_FLATTENED_EXPRESSION,
                    json!({"result": {"result": {"type": "string", "value": ""}}}),
                ),
                CdpStep::attribute(
                    SHADOW_MOUNTED_ERROR_EXPRESSION,
                    json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
                ),
                CdpStep::attribute(
                    OG_READY_EXPRESSION,
                    json!({"result": {"result": {"type": "string", "value": ""}}}),
                ),
                CdpStep::attribute(
                    OG_ERROR_EXPRESSION,
                    json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
                ),
            ],
            |client, deadline| {
                let measurement: Value = client
                    .evaluate_json("Promise.resolve({answer: 42})", deadline)
                    .unwrap();
                assert_eq!(measurement, json!({"answer": 42}));
                wait_for_pdf_flattening(client, deadline).unwrap();
                client
                    .ensure_status_succeeded(
                        SHADOW_MOUNTED_ERROR_EXPRESSION,
                        "PDF slide initialization",
                        deadline,
                    )
                    .unwrap();
                wait_for_og_ready(client, deadline).unwrap();
                client
                    .ensure_status_succeeded(
                        OG_ERROR_EXPRESSION,
                        "OG slide initialization",
                        deadline,
                    )
                    .unwrap();
            },
        );
    }

    fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
        if let Some(message) = payload.downcast_ref::<String>() {
            message
        } else if let Some(message) = payload.downcast_ref::<&str>() {
            message
        } else {
            panic!("expected a string panic payload");
        }
    }

    #[test]
    fn export_cdp_peer_panic_takes_priority_over_client_panic() {
        let peer_result = thread::spawn(|| {
            assert_eq!("Page.enable", "DOM.enable", "command 0");
        })
        .join();
        let client_result =
            std::panic::catch_unwind(|| panic!("client unwrap after dropped socket"));
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish_cdp_peer(client_result, peer_result);
        }))
        .unwrap_err();
        let message = panic_message(failure.as_ref());
        assert!(message.contains("command 0"), "{message}");
        assert!(message.contains("Page.enable"), "{message}");
        assert!(message.contains("DOM.enable"), "{message}");
        assert!(!message.contains("client unwrap"), "{message}");

        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish_cdp_peer(Err(Box::new("client assertion")), Ok(()));
        }))
        .unwrap_err();
        assert_eq!(panic_message(failure.as_ref()), "client assertion");
    }

    #[test]
    fn export_cdp_fake_peer_surfaces_method_and_parameter_mismatches() {
        for (method, params, expected) in [
            ("DOM.enable", json!({}), "command 0"),
            (
                "Page.enable",
                json!({"unexpected": true}),
                "Page.enable parameters",
            ),
        ] {
            let failure = std::panic::catch_unwind(|| {
                with_cdp_peer(
                    vec![CdpStep::result(method, params, json!({}))],
                    |client, deadline| {
                        client.page_enable(deadline).unwrap();
                    },
                );
            })
            .unwrap_err();
            let message = panic_message(failure.as_ref());
            assert!(
                message.contains(expected),
                "expected the peer mismatch; got: {message}"
            );
            assert!(message.contains("left:"), "{message}");
            assert!(message.contains("right:"), "{message}");
        }
    }

    #[test]
    fn export_cdp_fast_png_request_only_changes_encoding() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        let default = PngCaptureRequest::new(clip).parameters();
        assert_eq!(
            default.to_string(),
            r#"{"format":"png","clip":{"x":1600.25,"y":2000.5,"width":256.5,"height":128.25,"scale":1}}"#
        );
        let mut expected = default;
        expected["optimizeForSpeed"] = json!(true);
        assert_eq!(PngCaptureRequest::fast(clip).parameters(), expected);
    }

    #[test]
    fn export_cdp_capture_requests_never_go_beyond_viewport() {
        let clip = ScreenshotClip::new(0.0, 0.0, 800.0, 600.0).unwrap();
        let viewport = PngCaptureRequest::for_og(DeviceMetrics::new(800, 600, 1.0).unwrap());
        assert_eq!(
            viewport.parameters().to_string(),
            r#"{"format":"png","clip":{"x":0,"y":0,"width":800,"height":600,"scale":1}}"#
        );
        let within = PngCaptureRequest::new(clip);
        assert!(within.parameters().get("captureBeyondViewport").is_none());
        let beyond =
            PngCaptureRequest::new(ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap());
        assert_eq!(
            beyond.parameters(),
            json!({"format": "png",
            "clip": {"x": 1600.25, "y": 2000.5, "width": 256.5, "height": 128.25, "scale": 1}})
        );
    }

    #[test]
    fn export_cdp_navigation_context_retry_is_confined_to_readiness() {
        for message in [
            "Execution context was destroyed.",
            "Cannot find default execution context",
        ] {
            // The peer rejects any second command, so a mutating evaluation
            // must surface the protocol error after exactly one send.
            with_cdp_peer(
                vec![CdpStep::evaluation(
                    "mutate()",
                    json!({"error": {"code": -32000, "message": message}}),
                )],
                |client, deadline| {
                    let err = client
                        .evaluate_json::<Value>("mutate()", deadline)
                        .unwrap_err();
                    assert!(err.downcast_ref::<CdpProtocolError>().is_some(), "{err}");
                    assert!(err.to_string().contains(message), "{err}");
                },
            );

            with_cdp_peer(
                vec![
                    CdpStep::attribute(
                        PDF_FLATTENED_EXPRESSION,
                        json!({"error": {"code": -32000, "message": message}}),
                    ),
                    CdpStep::attribute(
                        PDF_FLATTENED_EXPRESSION,
                        json!({"result": {"result": {"type": "string", "value": ""}}}),
                    ),
                    CdpStep::attribute(
                        SHADOW_MOUNTED_ERROR_EXPRESSION,
                        json!({"error": {"code": -32000, "message": message}}),
                    ),
                ],
                |client, deadline| {
                    wait_for_pdf_flattening(client, deadline).unwrap();
                    let err = client
                        .ensure_status_succeeded(
                            SHADOW_MOUNTED_ERROR_EXPRESSION,
                            "PDF slide initialization",
                            deadline,
                        )
                        .unwrap_err();
                    assert!(err.downcast_ref::<CdpProtocolError>().is_some(), "{err}");
                    assert!(err.to_string().contains(message), "{err}");
                },
            );
        }
    }

    #[test]
    fn export_cdp_readiness_context_timeout_keeps_attribute_help() {
        let err = wait_for_pdf_flattening_with(Instant::now(), |_| {
            Err(correlate_cdp_response(
                r#"{"id":1,"error":{"code":-32000,"message":"Execution context was destroyed"}}"#,
                1,
                None,
            )
            .unwrap_err())
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "timed out waiting for PDF flattening readiness attribute data-peitho-pdf-flattened"
        );
        assert_eq!(err.help().unwrap().to_string(), "PDF flattening readiness must appear in data-peitho-pdf-flattened before the export deadline");
    }

    #[test]
    fn export_cdp_attribute_decoding_keeps_label_specific_diagnostics() {
        let details = json!({"text": "layout initialization exploded"});
        for (response, expected) in [
            (
                json!({"exceptionDetails": details}),
                format!("Chrome failed to read PDF slide initialization status: {details}"),
            ),
            (
                json!({"result": {"type": "boolean", "value": true}}),
                "Chrome returned unexpected PDF slide initialization status: true".to_owned(),
            ),
            (
                json!({"result": {"type": "string"}}),
                "Chrome Runtime.evaluate response omitted the PDF slide initialization status"
                    .to_owned(),
            ),
        ] {
            let err =
                validate_status_evaluation(&response, "PDF slide initialization").unwrap_err();
            assert_eq!(err.to_string(), expected);
        }
        for (response, expected) in [
            (
                json!({"exceptionDetails": details}),
                format!("Chrome failed to evaluate PDF flattening readiness: {details}"),
            ),
            (
                json!({"result": {"type": "boolean", "value": true}}),
                "Chrome returned unexpected PDF flattening readiness value: true".to_owned(),
            ),
            (
                json!({"result": {"type": "string"}}),
                "Chrome Runtime.evaluate response omitted the PDF flattening readiness value"
                    .to_owned(),
            ),
        ] {
            let err = decode_attribute_evaluation(
                &response,
                "PDF flattening",
                AttributePurpose::Readiness,
            )
            .unwrap_err();
            assert_eq!(err.to_string(), expected);
        }
    }

    #[test]
    fn export_cdp_readiness_evaluation_keeps_label_specific_diagnostics() {
        let details = json!({"text": "readiness evaluation exploded"});
        for (response, expected) in [
            (
                json!({"exceptionDetails": details}),
                format!("Chrome failed to evaluate PDF flattening readiness: {details}"),
            ),
            (
                json!({"result": {"type": "boolean", "value": true}}),
                "Chrome returned unexpected PDF flattening readiness value: true".to_owned(),
            ),
            (
                json!({"result": {"type": "string"}}),
                "Chrome Runtime.evaluate response omitted the PDF flattening readiness value"
                    .to_owned(),
            ),
        ] {
            with_cdp_peer(
                vec![CdpStep::attribute(
                    PDF_FLATTENED_EXPRESSION,
                    json!({"result": response}),
                )],
                |client, deadline| {
                    let err = client.pdf_flattening_ready(deadline).unwrap_err();
                    assert_eq!(err.to_string(), expected);
                },
            );
        }
    }

    #[test]
    fn export_cdp_evaluation_rejects_unserializable_numbers_explicitly() {
        for token in ["NaN", "Infinity", "-Infinity", "-0"] {
            let err = decode_evaluation::<Value>(
                &json!({"result": {"type": "number", "unserializableValue": token}}),
            )
            .unwrap_err();
            assert!(
                matches!(err.downcast_ref::<CdpEvaluationError>(), Some(CdpEvaluationError::UnserializableValue(value)) if value.as_str() == Some(token))
            );
            let message = err.to_string();
            assert!(message.contains("unserializableValue"), "{message}");
            assert!(message.contains(token), "{message}");
            assert!(!message.contains("omitted"), "{message}");
        }
    }

    #[test]
    fn og_capture_reuses_strict_evaluation_and_capture_at_scale_one() {
        let png = test_png();
        for initialization_error in [None, Some("layout initialization failed")] {
            let status = if let Some(message) = initialization_error {
                json!({"type": "string", "value": message})
            } else {
                json!({"type": "object", "subtype": "null", "value": null})
            };
            let mut steps = vec![
                CdpStep::result(
                    "Emulation.setDeviceMetricsOverride",
                    json!({"width": 800, "height": 600, "deviceScaleFactor": 1, "mobile": false}),
                    json!({}),
                ),
                CdpStep::result("Page.enable", json!({}), json!({})),
                CdpStep::result(
                    "Page.navigate",
                    json!({"url": "file:///og.html"}),
                    json!({"frameId": "og"}),
                ),
                CdpStep::attribute(
                    OG_READY_EXPRESSION,
                    json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
                ),
                CdpStep::attribute(
                    OG_READY_EXPRESSION,
                    json!({"error": {"code": -32000, "message": "Cannot find default execution context"}}),
                ),
                CdpStep::attribute(
                    OG_READY_EXPRESSION,
                    json!({"result": {"result": {"type": "string", "value": ""}}}),
                ),
                CdpStep::attribute(OG_ERROR_EXPRESSION, json!({"result": {"result": status}})),
            ];
            if initialization_error.is_none() {
                steps.push(CdpStep::result(
                    "Page.captureScreenshot",
                    json!({"format": "png", "clip": {"x": 0, "y": 0, "width": 800, "height": 600, "scale": 1}}),
                    json!({"data": base64::engine::general_purpose::STANDARD.encode(&png)}),
                ));
            }
            with_cdp_peer(steps, |client, deadline| {
                let result = client.capture_og_png("file:///og.html", 800, 600, deadline);
                if let Some(message) = initialization_error {
                    assert_eq!(
                        result.unwrap_err().to_string(),
                        format!("OG slide initialization failed: {message}")
                    );
                } else {
                    assert_eq!(result.unwrap().as_ref(), png);
                }
            });
        }
    }

    #[test]
    fn export_cdp_png_decoder_rejects_missing_invalid_and_empty_captures() {
        let png = test_png();
        let capture = decode_png_capture(
            &json!({"data": base64::engine::general_purpose::STANDARD.encode(&png)}),
        )
        .unwrap();
        assert_eq!(capture.as_ref(), png);
        for (response, expected) in [
            (json!({}), "omitted base64 PNG data"),
            (json!({"data": null}), "omitted base64 PNG data"),
            (json!({"data": 17}), "omitted base64 PNG data"),
            (json!({"data": "%%%"}), "invalid base64 PNG data"),
            (json!({"data": ""}), "empty PNG"),
            (
                json!({"data": base64::engine::general_purpose::STANDARD.encode(b"not a PNG")}),
                "invalid PNG signature",
            ),
            (
                json!({"data": base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a")}),
                "invalid PNG signature",
            ),
            (
                json!({"data": base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1aX")}),
                "invalid PNG signature",
            ),
        ] {
            let err = decode_png_capture(&response).unwrap_err();
            assert!(err.to_string().contains(expected), "{err}");
        }
    }

    #[test]
    fn export_cdp_font_decoder_requires_actual_families_and_valid_node_ids() {
        assert_eq!(
            decode_platform_fonts(json!({"fonts": []}))
                .unwrap_err()
                .to_string(),
            "Chrome reported no platform fonts for the node (no rendered text in its subtree)"
        );
        let report = decode_platform_fonts(json!({"fonts": [
            {"familyName": "Actual Latin", "postScriptName": "ActualLatin-Regular", "isCustomFont": false, "glyphCount": 3},
            {"familyName": "Actual Fallback", "isCustomFont": true, "glyphCount": 2}
        ]})).unwrap();
        assert_eq!(report.fonts()[0].family_name, "Actual Latin");
        assert_eq!(report.fonts()[1].family_name, "Actual Fallback");
        assert!(report.fonts()[1].is_custom_font);
        assert_eq!(report.fonts()[1].post_script_name, None);
        for response in [
            json!({}),
            json!({"fonts": null}),
            json!({"fonts": [{"familyName": "Incomplete"}]}),
            json!({"fonts": [{"familyName": " ", "isCustomFont": false, "glyphCount": 1}]}),
            json!({"fonts": [{"familyName": "Actual", "isCustomFont": "true", "glyphCount": 1}]}),
            json!({"fonts": [{"familyName": "Actual", "isCustomFont": false, "glyphCount": -1}]}),
        ] {
            let err = decode_platform_fonts(response).unwrap_err();
            assert!(
                err.to_string().contains("CSS.getPlatformFontsForNode"),
                "{err}"
            );
        }
        assert!(decode_node_id(None, "DOM.getDocument").is_err());
        for value in [json!(0), json!(-1), json!(1.5), json!("1"), json!(null)] {
            assert!(decode_node_id(Some(&value), "DOM.querySelector").is_err());
        }
        assert_eq!(
            decode_node_id(Some(&json!(2)), "DOM.querySelector")
                .unwrap()
                .0
                .get(),
            2
        );
    }

    fn test_png() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[10, 20, 30])
                .unwrap();
        }
        bytes
    }

    fn invalid_evaluation_responses() -> Vec<Value> {
        vec![
            json!({"exceptionDetails": {"text": "Uncaught probe failure", "exception": {"description": "Error: probe exploded"}}}),
            // The retry substring inside a JS exception is still fatal.
            json!({"exceptionDetails": {"text": "Execution context was destroyed"}}),
            json!({}),
            json!({"result": {"type": "undefined"}}),
            json!({"result": {"type": "boolean"}}),
            json!({"result": {"type": "string", "value": "wrong target type"}}),
            json!({"result": {"type": "boolean", "value": 42}}),
            json!({"result": {"value": true}}),
        ]
    }

    #[test]
    fn export_cdp_evaluation_result_decoding_is_strict() {
        for (index, response) in invalid_evaluation_responses().iter().enumerate() {
            let err = decode_evaluation::<bool>(response).unwrap_err();
            let err = err.downcast_ref::<CdpEvaluationError>().unwrap();
            match index {
                0 | 1 => assert!(matches!(err, CdpEvaluationError::JavaScriptException(_))),
                2 => assert!(matches!(err, CdpEvaluationError::MissingResult)),
                3 | 4 => assert!(matches!(err, CdpEvaluationError::MissingValue)),
                _ => assert!(matches!(err, CdpEvaluationError::WrongType(_))),
            }
        }
        let err = decode_evaluation::<Value>(&invalid_evaluation_responses()[0])
            .unwrap_err()
            .to_string();
        assert!(err.contains("Uncaught probe failure"), "{err}");
        assert!(err.contains("Error: probe exploded"), "{err}");
        for remote in [
            json!({"type": "object", "subtype": "null", "value": null}),
            json!({"type": "object", "subtype": "null"}),
        ] {
            assert_eq!(
                decode_evaluation::<Option<String>>(&json!({"result": remote})).unwrap(),
                None
            );
        }
        assert_eq!(
            decode_evaluation::<Vec<u32>>(&json!({"result": {"type": "object", "value": [1, 2]}}))
                .unwrap(),
            [1, 2]
        );
    }

    #[test]
    fn export_cdp_geometry_rejects_invalid_metrics_and_clips() {
        assert!(ScreenshotClip::new(0.5, 2000.25, 4.5, 3.25).is_ok());
        assert!(ScreenshotClip::new(0.0, 0.0, 1.0, 1.0).is_ok());
        for coordinates in [
            [-0.5, 0.0, 1.0, 1.0],
            [0.0, -0.5, 1.0, 1.0],
            [f64::NAN, 0.0, 1.0, 1.0],
            [0.0, f64::INFINITY, 1.0, 1.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0, 1.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0, -1.0],
            [0.0, 0.0, f64::INFINITY, 1.0],
            [0.0, 0.0, 1.0, f64::NAN],
        ] {
            assert!(ScreenshotClip::new(
                coordinates[0],
                coordinates[1],
                coordinates[2],
                coordinates[3]
            )
            .is_err());
        }
        for (width, height, scale) in [
            (0, 600, 2.0),
            (800, 0, 2.0),
            (10_000_001, 600, 2.0),
            (800, 10_000_001, 2.0),
            (800, 600, 0.0),
            (800, 600, -1.0),
            (800, 600, f64::NAN),
            (800, 600, f64::INFINITY),
        ] {
            assert!(DeviceMetrics::new(width, height, scale).is_err());
        }
    }

    #[test]
    fn og_readiness_retries_null_and_transient_contexts_and_names_attribute_on_timeout() {
        let transient = correlate_cdp_response(
            r#"{"id":7,"error":{"code":-32000,"message":"Cannot find default execution context"}}"#,
            7,
            None,
        )
        .unwrap_err();
        let mut responses = std::collections::VecDeque::from([Ok(false), Err(transient), Ok(true)]);
        wait_for_og_ready_with(Instant::now() + Duration::from_secs(1), |_| {
            responses.pop_front().unwrap()
        })
        .unwrap();
        assert!(responses.is_empty());
        let err = wait_for_og_ready_with(Instant::now(), |_| Ok(false)).unwrap_err();
        assert!(err.to_string().contains("data-peitho-og-ready"), "{err}");
        let err = wait_for_og_ready_with(Instant::now(), |_| {
            Err(miette::miette!(
                "timed out waiting for Chrome CDP method Runtime.evaluate"
            ))
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "timed out waiting for Chrome CDP method Runtime.evaluate"
        );
    }

    #[test]
    fn devtools_active_port_uses_first_line() {
        assert_eq!(
            parse_devtools_active_port("43127\n/devtools/browser/abc\n").unwrap(),
            43127
        );
    }

    #[test]
    fn devtools_active_port_rejects_missing_invalid_and_zero_ports() {
        for contents in ["", "not-a-port\n", "0\n"] {
            let err = parse_devtools_active_port(contents).unwrap_err();
            assert!(
                err.to_string().contains("DevToolsActivePort"),
                "contents {contents:?}, actual error: {err}"
            );
        }
    }

    #[test]
    fn http_body_is_complete_at_content_length_without_waiting_for_eof() {
        let response = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\nhello worldbytes from a still-open connection";

        assert_eq!(
            parse_http_body(response).unwrap(),
            Some(&b"hello world"[..])
        );
    }

    #[test]
    fn http_body_waits_for_all_content_length_bytes() {
        let response = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello";

        assert_eq!(parse_http_body(response).unwrap(), None);
    }

    #[test]
    fn http_body_rejects_non_success_and_missing_content_length() {
        for response in [
            &b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"[..],
            &b"HTTP/1.1 200 OK\r\nConnection: keep-alive\r\n\r\n[]"[..],
        ] {
            assert!(parse_http_body(response).is_err());
        }
    }

    #[test]
    fn target_list_selects_page_websocket_url() {
        let body = br#"[
            {"id":"worker","type":"service_worker","webSocketDebuggerUrl":"ws://localhost:43127/devtools/page/worker"},
            {"id":"page","type":"page","webSocketDebuggerUrl":"ws://localhost:43127/devtools/page/page-id"}
        ]"#;

        assert_eq!(
            parse_page_websocket_url(body).unwrap(),
            Some("ws://localhost:43127/devtools/page/page-id".to_owned())
        );
    }

    #[test]
    fn target_list_reports_not_ready_without_page_websocket_url() {
        for body in [
            &br#"[]"#[..],
            &br#"[{"type":"service_worker","webSocketDebuggerUrl":"ws://localhost/worker"}]"#[..],
            &br#"[{"type":"page"}]"#[..],
        ] {
            assert_eq!(parse_page_websocket_url(body).unwrap(), None);
        }

        let err = parse_page_websocket_url(b"not JSON").unwrap_err();
        assert!(
            err.to_string()
                .contains("failed to parse Chrome target list JSON"),
            "actual error: {err}"
        );
    }

    #[test]
    fn page_target_discovery_retries_only_not_ready_results() {
        let mut attempts = 0;
        let url = wait_for_page_websocket_url_with(Instant::now() + Duration::from_secs(1), |_| {
            attempts += 1;
            if attempts < 3 {
                Ok(None)
            } else {
                Ok(Some("ws://127.0.0.1/devtools/page/ready".to_owned()))
            }
        })
        .unwrap();

        assert_eq!(url, "ws://127.0.0.1/devtools/page/ready");
        assert_eq!(attempts, 3);

        let mut fatal_attempts = 0;
        let err = wait_for_page_websocket_url_with(Instant::now() + Duration::from_secs(1), |_| {
            fatal_attempts += 1;
            Err(miette::miette!("invalid target-list JSON"))
        })
        .unwrap_err();
        assert!(err.to_string().contains("invalid target-list JSON"));
        assert_eq!(fatal_attempts, 1);
    }

    #[test]
    fn websocket_url_is_rewritten_to_ipv4_loopback() {
        assert_eq!(
            loopback_websocket_url(
                43127,
                "ws://localhost:43127/devtools/page/page-id?session=one"
            )
            .unwrap(),
            "ws://127.0.0.1:43127/devtools/page/page-id?session=one"
        );
    }

    #[test]
    fn cdp_connect_websocket_config_allows_unbounded_pdf_messages_and_frames() {
        let config = cdp_websocket_config();

        assert_eq!(config.max_message_size, None);
        assert_eq!(config.max_frame_size, None);
    }

    #[test]
    fn cdp_response_correlation_ignores_events_and_other_ids() {
        assert_eq!(
            correlate_cdp_response(r#"{"method":"Page.loadEventFired","params":{}}"#, 7, None)
                .unwrap(),
            None
        );
        assert_eq!(
            correlate_cdp_response(r#"{"id":6,"result":{"ignored":true}}"#, 7, None).unwrap(),
            None
        );

        let result = correlate_cdp_response(r#"{"id":7,"result":{"frameId":"frame-1"}}"#, 7, None)
            .unwrap()
            .unwrap();
        assert_eq!(result["frameId"], "frame-1");
    }

    #[test]
    fn cdp_response_correlation_surfaces_protocol_errors() {
        let err = correlate_cdp_response(
            r#"{"id":7,"error":{"code":-32601,"message":"Method not found"}}"#,
            7,
            None,
        )
        .unwrap_err();

        assert!(
            err.to_string().contains("Method not found"),
            "actual error: {err}"
        );
    }

    #[test]
    fn navigation_context_protocol_errors_are_the_only_transient_readiness_errors() {
        for message in [
            "Execution context was destroyed.",
            "Cannot find default execution context",
        ] {
            let response = format!(
                r#"{{"id":7,"error":{{"code":-32000,"message":{}}}}}"#,
                serde_json::to_string(message).unwrap()
            );
            let err = correlate_cdp_response(&response, 7, None).unwrap_err();
            assert!(
                is_transient_navigation_context_error(&err),
                "actual error: {err}"
            );
        }

        let other_protocol_error = correlate_cdp_response(
            r#"{"id":7,"error":{"code":-32000,"message":"Permission denied"}}"#,
            7,
            None,
        )
        .unwrap_err();
        assert!(!is_transient_navigation_context_error(
            &other_protocol_error
        ));

        let exception_details = miette::miette!(
            "Chrome failed to evaluate PDF flattening readiness: Execution context was destroyed"
        );
        assert!(!is_transient_navigation_context_error(&exception_details));
    }

    #[test]
    fn flattening_readiness_retries_transient_navigation_context_errors() {
        let transient = correlate_cdp_response(
            r#"{"id":7,"error":{"code":-32000,"message":"Execution context was destroyed."}}"#,
            7,
            None,
        )
        .unwrap_err();
        let mut responses = std::collections::VecDeque::from([Err(transient), Ok(false), Ok(true)]);

        wait_for_pdf_flattening_with(Instant::now() + Duration::from_secs(1), |_| {
            responses.pop_front().unwrap()
        })
        .unwrap();

        assert!(responses.is_empty());
    }

    #[test]
    fn shadow_mounted_error_evaluation_fails_with_the_recorded_message() {
        assert_eq!(
            SHADOW_MOUNTED_ERROR_EXPRESSION,
            "document.documentElement?.getAttribute('data-peitho-shadow-mounted-error') ?? null"
        );
        validate_status_evaluation(
            &json!({
                "result": { "type": "object", "subtype": "null", "value": null }
            }),
            "PDF slide initialization",
        )
        .unwrap();

        let err = validate_status_evaluation(
            &json!({
                "result": {
                    "type": "string",
                    "value": "Unable to announce parsed slides: \"intro\" matched 2"
                }
            }),
            "PDF slide initialization",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "PDF slide initialization failed: Unable to announce parsed slides: \"intro\" matched 2"
        );
    }

    #[test]
    fn pdf_step_pages_error_evaluation_fails_with_the_recorded_message() {
        assert_eq!(
            PDF_STEP_PAGES_ERROR_EXPRESSION,
            "document.documentElement?.getAttribute('data-peitho-pdf-step-pages-error') ?? null"
        );
        validate_status_evaluation(
            &json!({
                "result": { "type": "object", "subtype": "null", "value": null }
            }),
            "PDF reveal-step page expansion",
        )
        .unwrap();

        let err = validate_status_evaluation(
            &json!({
                "result": {
                    "type": "string",
                    "value": "failed to clone reveal page 1"
                }
            }),
            "PDF reveal-step page expansion",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "PDF reveal-step page expansion failed: failed to clone reveal page 1"
        );
    }

    #[test]
    fn flattening_readiness_keeps_other_cdp_errors_fatal() {
        let fatal = correlate_cdp_response(
            r#"{"id":7,"error":{"code":-32000,"message":"Permission denied"}}"#,
            7,
            None,
        )
        .unwrap_err();
        let mut fatal = Some(fatal);
        let mut attempts = 0;

        let err = wait_for_pdf_flattening_with(Instant::now() + Duration::from_secs(1), |_| {
            attempts += 1;
            Err(fatal.take().unwrap())
        })
        .unwrap_err();

        assert!(err.to_string().contains("Permission denied"));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn flattening_readiness_timeout_has_readiness_specific_help() {
        let err = wait_for_pdf_flattening_with(Instant::now(), |_| Ok(false)).unwrap_err();
        let message = err.to_string();

        assert!(
            message.contains("timed out waiting for PDF flattening readiness"),
            "actual error: {message}"
        );
        let help = err.help().expect("help must be present").to_string();
        assert!(
            help.contains("PDF flattening readiness must appear in data-peitho-pdf-flattened"),
            "actual help: {help}"
        );
    }
}
