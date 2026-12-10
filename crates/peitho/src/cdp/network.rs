//! Optional network settling for the export measurement document.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    rc::Rc,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    export_measure::{EXPORT_MEASUREMENT_PAGE_TIMEOUT, EXPORT_QUIET_PERIOD},
    CdpClient, POLL_INTERVAL,
};

pub(super) struct NetworkActivity {
    in_flight: BTreeMap<String, String>,
    last_event: Instant,
}

impl NetworkActivity {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            in_flight: BTreeMap::new(),
            last_event: now,
        }
    }

    pub(super) fn record(&mut self, event: &Value, now: Instant) {
        let Some(id) = event.pointer("/params/requestId").and_then(Value::as_str) else {
            return;
        };
        match event.get("method").and_then(Value::as_str) {
            Some("Network.requestWillBeSent") => {
                let Some(url) = event.pointer("/params/request/url").and_then(Value::as_str) else {
                    return;
                };
                let resource_type = event.pointer("/params/type").and_then(Value::as_str);
                let scheme = url.split_once(':').map(|(scheme, _)| scheme);
                if matches!(resource_type, Some("WebSocket" | "EventSource" | "Media"))
                    || scheme.is_some_and(|scheme| {
                        scheme.eq_ignore_ascii_case("data") || scheme.eq_ignore_ascii_case("blob")
                    })
                {
                    // A redirect can reuse a tracked id for an ignored URL.
                    if self.in_flight.remove(id).is_some() {
                        self.last_event = now;
                    }
                    return;
                }
                // Redirects reuse the id; replace the URL rather than counting twice.
                self.in_flight.insert(id.to_owned(), diagnostic_url(url));
                self.last_event = now;
            }
            Some("Network.loadingFinished" | "Network.loadingFailed")
                if self.in_flight.remove(id).is_some() =>
            {
                self.last_event = now;
            }
            // requestServedFromCache is not terminal: cached requests still emit
            // loadingFinished (Network.pdl), after their body has loaded.
            _ => {}
        }
    }

    fn is_idle(&self, now: Instant) -> bool {
        self.in_flight.is_empty()
            && now.saturating_duration_since(self.last_event) >= EXPORT_QUIET_PERIOD
    }

    fn in_flight_urls(&self) -> Vec<String> {
        self.in_flight.values().take(3).cloned().collect()
    }
}

fn diagnostic_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return "<invalid URL>".into();
    };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.into()
}

/// Enabling tracking returns the sole handle that can wait on that client.
/// The borrow keeps it paired with its connection through navigation/readiness.
pub struct ExportNetworkTracking<'a> {
    client: &'a mut CdpClient,
    activity: Rc<RefCell<NetworkActivity>>,
}

impl<'a> ExportNetworkTracking<'a> {
    pub(super) fn new(client: &'a mut CdpClient, activity: Rc<RefCell<NetworkActivity>>) -> Self {
        Self { client, activity }
    }

    pub fn wait_for_idle(mut self, deadline: Instant) -> miette::Result<SettledExportPage<'a>> {
        let outcome =
            wait_for_network_idle_with(&mut self, EXPORT_MEASUREMENT_PAGE_TIMEOUT, deadline)?;
        Ok(SettledExportPage {
            tracking: self,
            outcome,
        })
    }
}

/// Proof that this client's network wait completed, including a soft timeout.
/// Only the idle wait can create it; measurement consumes it before releasing
/// the client, so another navigation cannot slip between waiting and measuring.
pub struct SettledExportPage<'a> {
    tracking: ExportNetworkTracking<'a>,
    outcome: NetworkIdleOutcome,
}

impl<'a> SettledExportPage<'a> {
    pub fn outcome(&self) -> &NetworkIdleOutcome {
        &self.outcome
    }

    pub(super) fn into_tracking(self) -> ExportNetworkTracking<'a> {
        self.tracking
    }
}

impl Deref for ExportNetworkTracking<'_> {
    type Target = CdpClient;
    fn deref(&self) -> &Self::Target {
        self.client
    }
}

impl DerefMut for ExportNetworkTracking<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.client
    }
}

impl Drop for ExportNetworkTracking<'_> {
    fn drop(&mut self) {
        self.client.network = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkIdleOutcome {
    Idle,
    TimedOut {
        budget: Duration,
        in_flight_urls: Vec<String>,
    },
}

pub(super) trait NetworkIdleClient {
    fn network_is_idle(&self, now: Instant) -> bool;
    fn in_flight_urls(&self) -> Vec<String>;
    /// Read CDP events while waiting for a cheap round trip, bounded by deadline.
    fn poll_network(&mut self, deadline: Instant) -> miette::Result<()>;
    fn now(&self) -> Instant {
        Instant::now()
    }
}

impl NetworkIdleClient for ExportNetworkTracking<'_> {
    fn network_is_idle(&self, now: Instant) -> bool {
        self.activity.borrow().is_idle(now)
    }
    fn in_flight_urls(&self) -> Vec<String> {
        self.activity.borrow().in_flight_urls()
    }

    fn poll_network(&mut self, deadline: Instant) -> miette::Result<()> {
        // call() reads events throughout this paced round trip, even if scripts
        // block its short page timer.
        let expression = format!(
            "new Promise(resolve => setTimeout(() => resolve(true), {}))",
            POLL_INTERVAL.as_millis()
        );
        self.client
            .evaluate_json::<bool>(&expression, deadline)
            .map(|_| ())
    }
}

pub(super) fn wait_for_network_idle_with(
    client: &mut impl NetworkIdleClient,
    timeout: Duration,
    operation_deadline: Instant,
) -> miette::Result<NetworkIdleOutcome> {
    let started = client.now();
    let deadline = (started + timeout).min(operation_deadline);
    let budget = deadline.saturating_duration_since(started);
    loop {
        if client.now() >= deadline {
            break;
        }
        // Always read events before checking idle, including on the first poll:
        // a new request may already be queued behind the preceding CDP response.
        if let Err(error) = client.poll_network(deadline) {
            if error.downcast_ref::<super::CdpTimeout>().is_some() && client.now() >= deadline {
                break;
            }
            return Err(error);
        }
        let now = client.now();
        if now >= deadline {
            break;
        }
        if client.network_is_idle(now) {
            return Ok(NetworkIdleOutcome::Idle);
        }
    }
    Ok(NetworkIdleOutcome::TimedOut {
        budget,
        in_flight_urls: client.in_flight_urls(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use serde_json::json;

    use super::*;

    fn request(id: &str, resource_type: &str, url: &str) -> Value {
        json!({"method":"Network.requestWillBeSent", "params":{
            "requestId": id, "type": resource_type, "request":{"url": url}
        }})
    }

    fn terminal(method: &str, id: &str) -> Value {
        json!({"method": method, "params":{"requestId": id}})
    }

    #[test]
    fn network_tracker_strips_url_secrets_before_retaining_pending_requests() {
        let start = Instant::now();
        let mut tracker = NetworkActivity::new(start);
        for (index, url) in [
            "https://user:password@example.test/path?token=secret#private",
            "https://u:p@[::1]:8123/file?signature=secret#private",
            "file:///tmp/page.js?token=secret#private",
        ]
        .iter()
        .enumerate()
        {
            tracker.record(&request(&index.to_string(), "Fetch", url), start);
        }
        assert_eq!(
            tracker.in_flight_urls(),
            [
                "https://example.test/path",
                "https://[::1]:8123/file",
                "file:///tmp/page.js"
            ]
        );
        let retained = format!("{:?}", tracker.in_flight);
        for secret in [
            "user",
            "password",
            "secret",
            "private",
            "token",
            "signature",
        ] {
            assert!(!retained.contains(secret), "{retained}");
        }
    }

    #[test]
    fn network_tracker_balances_requests_finishes_and_redirects() {
        let start = Instant::now();
        let mut tracker = NetworkActivity::new(start);
        tracker.record(&request("1", "Script", "file:///module.js"), start);
        tracker.record(
            &request("2", "Fetch", "https://example.test/types.d.ts"),
            start,
        );
        tracker.record(&request("2", "Fetch", "https://cdn.test/types.d.ts"), start);
        assert_eq!(tracker.in_flight.len(), 2);
        assert_eq!(tracker.in_flight["2"], "https://cdn.test/types.d.ts");
        tracker.record(&terminal("Network.loadingFinished", "1"), start);
        assert!(!tracker.is_idle(start + Duration::from_secs(10)));
        let finished = start + Duration::from_secs(10);
        tracker.record(&terminal("Network.loadingFinished", "2"), finished);
        assert!(tracker.in_flight.is_empty());
        assert!(!tracker.is_idle(finished + Duration::from_millis(499)));
        assert!(tracker.is_idle(finished + Duration::from_millis(500)));
    }

    #[test]
    fn network_tracker_balances_failed_and_cached_requests() {
        let start = Instant::now();
        let mut tracker = NetworkActivity::new(start);
        tracker.record(&request("1", "Stylesheet", "file:///style.css"), start);
        tracker.record(&terminal("Network.requestServedFromCache", "1"), start);
        assert!(!tracker.is_idle(start + Duration::from_secs(10)));
        tracker.record(&terminal("Network.loadingFinished", "1"), start);
        tracker.record(&request("2", "Image", "file:///missing.png"), start);
        let failed = start + Duration::from_secs(1);
        tracker.record(&terminal("Network.loadingFailed", "2"), failed);
        assert!(tracker.in_flight.is_empty());
        assert!(!tracker.is_idle(failed + Duration::from_millis(499)));
        assert!(tracker.is_idle(failed + Duration::from_millis(500)));
    }

    #[test]
    fn network_tracker_ignores_streams_local_schemes_and_unrelated_events() {
        let start = Instant::now();
        let mut tracker = NetworkActivity::new(start);
        for (kind, url) in [
            ("WebSocket", "wss://example.test/live"),
            ("EventSource", "https://example.test/events"),
            ("Media", "file:///background.mp4"),
            ("Script", "data:text/javascript,export default 1"),
            ("Image", "blob:https://example.test/id"),
            ("Script", "DATA:text/javascript,export default 1"),
        ] {
            let now = start + Duration::from_secs(1);
            tracker.record(&request("ignored", kind, url), now);
            tracker.record(&terminal("Network.loadingFinished", "ignored"), now);
            tracker.record(&terminal("Network.loadingFailed", "ignored"), now);
            assert!(tracker.in_flight.is_empty(), "{kind} {url}");
            assert_eq!(tracker.last_event, start, "{kind} {url}");
        }
        for event in [
            json!({"method":"Page.loadEventFired", "params":{}}),
            json!({"method":"Network.requestWillBeSent", "params":{}}),
            terminal("Network.loadingFinished", "unknown"),
            terminal("Network.requestServedFromCache", "unknown"),
        ] {
            tracker.record(&event, start + Duration::from_secs(1));
        }
        assert!(tracker.is_idle(start + Duration::from_millis(500)));
    }

    #[test]
    fn network_tracker_removes_requests_redirected_to_ignored_urls() {
        let start = Instant::now();
        let mut tracker = NetworkActivity::new(start);
        tracker.record(
            &request("1", "Script", "https://example.test/script"),
            start,
        );
        let redirected = start + Duration::from_secs(1);
        tracker.record(&request("1", "Script", "data:text/javascript,"), redirected);
        assert!(tracker.in_flight.is_empty());
        assert!(!tracker.is_idle(redirected));
        assert!(tracker.is_idle(redirected + Duration::from_millis(500)));
    }

    #[test]
    fn network_tracker_requires_quiet_even_with_no_requests() {
        let start = Instant::now();
        let tracker = NetworkActivity::new(start);
        assert!(!tracker.is_idle(start));
        assert!(!tracker.is_idle(start + Duration::from_millis(499)));
        assert!(tracker.is_idle(start + Duration::from_millis(500)));
        assert!(tracker.is_idle(start + Duration::from_secs(1)));
    }

    #[test]
    fn network_events_interleaved_with_responses_reach_the_enabled_tracker() {
        let mut tracker = NetworkActivity::new(Instant::now());
        let messages = [
            request("1", "Fetch", "https://example.test/types.d.ts"),
            json!({"id":6, "result":{"ignored":true}}),
            terminal("Network.requestServedFromCache", "1"),
            request("2", "Script", "file:///module.js"),
            terminal("Network.loadingFinished", "1"),
            terminal("Network.loadingFailed", "2"),
            json!({"id":7, "result":{"value":"ready"}}),
        ];
        for (index, message) in messages.iter().enumerate() {
            let text = message.to_string();
            let result =
                super::super::correlate_cdp_response(&text, 7, Some(&mut tracker)).unwrap();
            if index < messages.len() - 1 {
                assert_eq!(result, None);
            } else {
                assert_eq!(result, Some(json!({"value":"ready"})));
            }
            if index == 2 {
                assert_eq!(
                    tracker.in_flight_urls(),
                    ["https://example.test/types.d.ts"]
                );
            }
            if index == 4 {
                assert_eq!(tracker.in_flight_urls(), ["file:///module.js"]);
            }
            // With tracking disabled, the exact same events are still ignored.
            assert_eq!(
                super::super::correlate_cdp_response(&text, 7, None).unwrap(),
                result
            );
        }
        assert!(tracker.in_flight.is_empty());
    }

    struct FakeClient {
        tracker: NetworkActivity,
        now: Instant,
        polls: VecDeque<(Instant, Vec<Value>, miette::Result<()>)>,
        deadlines: Vec<Instant>,
    }

    impl FakeClient {
        fn new(start: Instant, polls: Vec<(u64, Vec<Value>, miette::Result<()>)>) -> Self {
            Self {
                tracker: NetworkActivity::new(start),
                now: start,
                polls: polls
                    .into_iter()
                    .map(|(ms, events, result)| (start + Duration::from_millis(ms), events, result))
                    .collect(),
                deadlines: vec![],
            }
        }
    }

    impl NetworkIdleClient for FakeClient {
        fn now(&self) -> Instant {
            self.now
        }

        fn network_is_idle(&self, now: Instant) -> bool {
            self.tracker.is_idle(now)
        }
        fn in_flight_urls(&self) -> Vec<String> {
            self.tracker.in_flight_urls()
        }

        fn poll_network(&mut self, deadline: Instant) -> miette::Result<()> {
            self.deadlines.push(deadline);
            let (at, events, result) = self.polls.pop_front().expect("unexpected network poll");
            self.now = at;
            for event in events {
                self.tracker.record(&event, at);
            }
            result
        }
    }

    #[test]
    fn network_idle_wait_reads_queued_requests_then_waits_for_the_last_finish() {
        let start = Instant::now();
        let mut client = FakeClient::new(
            start,
            vec![
                (
                    600,
                    vec![request("1", "Fetch", "https://example.test/types.d.ts")],
                    Ok(()),
                ),
                (3500, vec![terminal("Network.loadingFinished", "1")], Ok(())),
                (3999, vec![], Ok(())),
                (4000, vec![], Ok(())),
            ],
        );
        let result = wait_for_network_idle_with(
            &mut client,
            Duration::from_secs(20),
            start + Duration::from_secs(60),
        )
        .unwrap();
        assert_eq!(result, NetworkIdleOutcome::Idle);
        assert_eq!(client.now, start + Duration::from_secs(4));
        assert_eq!(client.deadlines, vec![start + Duration::from_secs(20); 4]);
    }

    #[test]
    fn network_idle_wait_restarts_quiet_when_another_request_arrives() {
        let start = Instant::now();
        let mut client = FakeClient::new(
            start,
            vec![
                (
                    499,
                    vec![request("1", "Script", "file:///module.js")],
                    Ok(()),
                ),
                (600, vec![terminal("Network.loadingFinished", "1")], Ok(())),
                (1099, vec![], Ok(())),
                (1100, vec![], Ok(())),
            ],
        );
        assert_eq!(
            wait_for_network_idle_with(
                &mut client,
                Duration::from_secs(20),
                start + Duration::from_secs(60)
            )
            .unwrap(),
            NetworkIdleOutcome::Idle
        );
        assert_eq!(client.now, start + Duration::from_millis(1100));
    }

    #[test]
    fn network_idle_wait_times_out_without_failing_and_limits_pending_urls() {
        let start = Instant::now();
        let requests = (1..=4)
            .map(|id| {
                request(
                    &id.to_string(),
                    "Fetch",
                    &format!("https://example.test/{id}"),
                )
            })
            .collect();
        let mut client = FakeClient::new(
            start,
            vec![(25, requests, Ok(())), (20_000, vec![], Ok(()))],
        );
        assert_eq!(
            wait_for_network_idle_with(
                &mut client,
                Duration::from_secs(20),
                start + Duration::from_secs(60)
            )
            .unwrap(),
            NetworkIdleOutcome::TimedOut {
                budget: Duration::from_secs(20),
                in_flight_urls: (1..=3)
                    .map(|id| format!("https://example.test/{id}"))
                    .collect(),
            }
        );
    }

    #[test]
    fn network_idle_wait_can_expire_with_no_pending_requests() {
        let start = Instant::now();
        let mut client = FakeClient::new(
            start,
            vec![
                (
                    19_600,
                    vec![
                        request("1", "Fetch", "https://example.test/poll"),
                        terminal("Network.loadingFinished", "1"),
                    ],
                    Ok(()),
                ),
                (20_000, vec![], Ok(())),
            ],
        );
        assert_eq!(
            wait_for_network_idle_with(
                &mut client,
                Duration::from_secs(20),
                start + Duration::from_secs(60)
            )
            .unwrap(),
            NetworkIdleOutcome::TimedOut {
                budget: Duration::from_secs(20),
                in_flight_urls: vec![],
            }
        );
    }

    #[test]
    fn network_idle_wait_respects_the_operation_deadline_and_socket_timeout() {
        let start = Instant::now();
        let mut client = FakeClient::new(
            start,
            vec![(
                250,
                vec![],
                Err(miette::Report::new(super::super::CdpTimeout(
                    "socket timeout".into(),
                ))),
            )],
        );
        assert_eq!(
            wait_for_network_idle_with(
                &mut client,
                Duration::from_secs(20),
                start + Duration::from_millis(250)
            )
            .unwrap(),
            NetworkIdleOutcome::TimedOut {
                budget: Duration::from_millis(250),
                in_flight_urls: vec![],
            }
        );
        assert_eq!(client.deadlines, [start + Duration::from_millis(250)]);
    }

    #[test]
    fn network_idle_wait_preserves_transport_failures() {
        let start = Instant::now();
        let mut client = FakeClient::new(
            start,
            vec![(
                20_000,
                vec![],
                Err(miette::miette!("Chrome closed the CDP WebSocket")),
            )],
        );
        let error = wait_for_network_idle_with(
            &mut client,
            Duration::from_secs(20),
            start + Duration::from_secs(60),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Chrome closed the CDP WebSocket");
    }
}
