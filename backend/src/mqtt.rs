use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{broadcast, watch, RwLock};

use crate::db;
use crate::matching::{normalize_hex_color, normalize_job_token};
use crate::models::{AmsTray, PrinterLiveState, PrinterRecord, ServerEvent};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobTransitionResult {
    pub try_start: bool,
    pub try_finish: bool,
}

#[derive(Debug, Clone, Default)]
pub struct JobTransitionTracker {
    prev_gcode_state: Option<String>,
    last_start_signature: Option<(Option<String>, Option<String>)>,
}

fn normalized_non_empty(raw: Option<&str>) -> Option<String> {
    raw.map(normalize_job_token).filter(|s| !s.is_empty())
}

impl JobTransitionTracker {
    pub fn observe(
        &mut self,
        curr_gcode_state: Option<&str>,
        subtask_name: Option<&str>,
        gcode_file: Option<&str>,
    ) -> JobTransitionResult {
        let prev = self.prev_gcode_state.as_deref();
        let is_active = matches!(curr_gcode_state, Some("PREPARE" | "RUNNING"));
        let is_paused = matches!(curr_gcode_state, Some("PAUSE"));

        let try_finish = matches!(
            (prev, curr_gcode_state),
            (Some("RUNNING" | "PREPARE"), Some("FINISH"))
        );

        let mut try_start = false;
        if is_active {
            let sig = (
                normalized_non_empty(subtask_name),
                normalized_non_empty(gcode_file),
            );
            if sig.0.is_some() || sig.1.is_some() {
                let was_active_or_paused = matches!(prev, Some("PREPARE" | "RUNNING" | "PAUSE"));
                let signature_changed = self.last_start_signature.as_ref() != Some(&sig);
                if !was_active_or_paused || signature_changed {
                    try_start = true;
                    self.last_start_signature = Some(sig);
                }
            }
        } else if !is_paused {
            self.last_start_signature = None;
        }

        self.prev_gcode_state = curr_gcode_state.map(str::to_string);

        JobTransitionResult {
            try_start,
            try_finish,
        }
    }
}

/// Scoped TLS verifier used strictly for connecting to configured Bambu Lab
/// printers on the local LAN (port 8883), which present self-signed certs.
#[derive(Debug)]
struct BambuLanCertVerifier;

impl ServerCertVerifier for BambuLanCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        #[allow(deprecated)]
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn build_lan_tls_config() -> ClientConfig {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("rustls default protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(BambuLanCertVerifier))
        .with_no_client_auth()
}

fn build_mqtt_options(printer: &PrinterRecord, client_id_suffix: &str) -> MqttOptions {
    let client_id = format!("printqueue-{}-{}", printer.id, client_id_suffix);
    let mut opts = MqttOptions::new(client_id, &printer.lan_ip, 8883);
    opts.set_credentials("bblp", &printer.access_code);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_transport(Transport::Tls(TlsConfiguration::Rustls(Arc::new(
        build_lan_tls_config(),
    ))));
    opts
}

#[derive(Clone)]
pub struct MqttManager {
    pool: PgPool,
    states: Arc<RwLock<HashMap<String, PrinterLiveState>>>,
    cancels: Arc<RwLock<HashMap<String, watch::Sender<bool>>>>,
    events_tx: broadcast::Sender<ServerEvent>,
}

impl MqttManager {
    pub fn new(pool: PgPool, events_tx: broadcast::Sender<ServerEvent>) -> Self {
        Self {
            pool,
            states: Arc::new(RwLock::new(HashMap::new())),
            cancels: Arc::new(RwLock::new(HashMap::new())),
            events_tx,
        }
    }

    pub async fn start_all(&self) {
        if let Ok(printers) = db::list_printers(&self.pool).await {
            for printer in printers {
                if printer.enabled {
                    self.start_printer(printer).await;
                }
            }
        }
    }

    pub async fn restart_printer(&self, printer: PrinterRecord) {
        self.stop_printer(&printer.id).await;
        if printer.enabled {
            self.start_printer(printer).await;
        }
    }

    pub async fn stop_printer(&self, printer_id: &str) {
        if let Some(tx) = self.cancels.write().await.remove(printer_id) {
            let _ = tx.send(true);
        }
        self.states.write().await.remove(printer_id);
    }

    pub async fn get_states(&self) -> HashMap<String, PrinterLiveState> {
        self.states.read().await.clone()
    }

    pub async fn inject_demo_state(&self, state: PrinterLiveState) {
        self.states
            .write()
            .await
            .insert(state.printer_id.clone(), state);
    }

    pub async fn get_primary_ams(&self) -> (Vec<AmsTray>, Option<AmsTray>) {
        let states = self.states.read().await;
        let first_online = states
            .values()
            .find(|s| s.online && (!s.ams_trays.is_empty() || s.external_spool.is_some()))
            .or_else(|| {
                states
                    .values()
                    .find(|s| !s.ams_trays.is_empty() || s.external_spool.is_some())
            });

        match first_online {
            Some(s) => (s.ams_trays.clone(), s.external_spool.clone()),
            None => (Vec::new(), None),
        }
    }

    async fn start_printer(&self, printer: PrinterRecord) {
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.cancels
            .write()
            .await
            .insert(printer.id.clone(), cancel_tx);

        let initial = PrinterLiveState::offline(printer.id.clone());
        self.states
            .write()
            .await
            .insert(printer.id.clone(), initial.clone());

        let states = self.states.clone();
        let events_tx = self.events_tx.clone();
        let pool = self.pool.clone();

        tokio::spawn(async move {
            let report_topic = format!("device/{}/report", printer.serial);
            let request_topic = format!("device/{}/request", printer.serial);

            loop {
                if *cancel_rx.borrow() {
                    break;
                }

                let opts = build_mqtt_options(&printer, "live");
                let (client, mut eventloop) = AsyncClient::new(opts, 32);
                let mut tracker = JobTransitionTracker::default();

                let subscribe_client = client.clone();
                let r_topic = report_topic.clone();
                let req_topic = request_topic.clone();
                tokio::spawn(async move {
                    if subscribe_client
                        .subscribe(&r_topic, QoS::AtMostOnce)
                        .await
                        .is_ok()
                    {
                        let pushall = serde_json::json!({
                            "pushing": { "sequence_id": "0", "command": "pushall" }
                        });
                        let _ = subscribe_client
                            .publish(&req_topic, QoS::AtMostOnce, false, pushall.to_string())
                            .await;
                    }
                });

                loop {
                    tokio::select! {
                        changed = cancel_rx.changed() => {
                            if changed.is_err() || *cancel_rx.borrow() {
                                let _ = client.disconnect().await;
                                return;
                            }
                        }
                        ev = eventloop.poll() => {
                            match ev {
                                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                                    let mut map = states.write().await;
                                    if let Some(st) = map.get_mut(&printer.id) {
                                        st.online = true;
                                        st.last_error = None;
                                        st.last_seen_at = Some(Utc::now().to_rfc3339());
                                        let _ = events_tx.send(ServerEvent::PrinterState { state: Box::new(st.clone()) });
                                    }
                                }
                                Ok(Event::Incoming(Packet::Publish(p))) if p.topic == report_topic => {
                                    if let Ok(json) = serde_json::from_slice::<Value>(&p.payload) {
                                        let (transition, job_info, snapshot) = {
                                            let mut map = states.write().await;
                                            let st = map.entry(printer.id.clone()).or_insert_with(|| PrinterLiveState::offline(printer.id.clone()));
                                            merge_bambu_report(st, &json);
                                            let transition = tracker.observe(
                                                st.gcode_state.as_deref(),
                                                st.subtask_name.as_deref(),
                                                st.gcode_file.as_deref(),
                                            );
                                            (
                                                transition,
                                                (st.subtask_name.clone(), st.gcode_file.clone()),
                                                st.clone(),
                                            )
                                        };
                                        let _ = events_tx.send(ServerEvent::PrinterState { state: Box::new(snapshot) });
                                        if transition.try_start {
                                            if let Ok(true) = db::record_print_start(
                                                &pool,
                                                &printer.id,
                                                job_info.0.as_deref(),
                                                job_info.1.as_deref(),
                                            )
                                            .await
                                            {
                                                let _ = events_tx.send(ServerEvent::QueueUpdated {
                                                    reason: "print_started".to_string(),
                                                });
                                            }
                                        }
                                        if transition.try_finish {
                                            if let Ok(true) = db::record_print_completion(
                                                &pool,
                                                &printer.id,
                                                job_info.0.as_deref(),
                                                job_info.1.as_deref(),
                                            )
                                            .await
                                            {
                                                let _ = events_tx.send(ServerEvent::QueueUpdated {
                                                    reason: "print_completed".to_string(),
                                                });
                                            }
                                        }
                                    }
                                }
                                Err(err) => {
                                    let err_msg = format!("MQTT connection error: {err}");
                                    let mut map = states.write().await;
                                    if let Some(st) = map.get_mut(&printer.id) {
                                        st.online = false;
                                        st.last_error = Some(err_msg);
                                        let _ = events_tx.send(ServerEvent::PrinterState { state: Box::new(st.clone()) });
                                    }
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(10)) => {}
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            break;
                        }
                    }
                }
            }
        });
    }
}

pub async fn test_printer_connection(printer: &PrinterRecord) -> Result<PrinterLiveState, String> {
    let opts = build_mqtt_options(printer, "probe");
    let (client, mut eventloop) = AsyncClient::new(opts, 8);
    let report_topic = format!("device/{}/report", printer.serial);
    let request_topic = format!("device/{}/request", printer.serial);

    let mut state = PrinterLiveState::offline(printer.id.clone());

    let probe = async {
        client
            .subscribe(&report_topic, QoS::AtMostOnce)
            .await
            .map_err(|e| format!("subscribe failed: {e}"))?;

        let pushall = serde_json::json!({
            "pushing": { "sequence_id": "0", "command": "pushall" }
        });
        client
            .publish(&request_topic, QoS::AtMostOnce, false, pushall.to_string())
            .await
            .map_err(|e| format!("pushall request failed: {e}"))?;

        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    state.online = true;
                }
                Ok(Event::Incoming(Packet::Publish(p))) if p.topic == report_topic => {
                    if let Ok(json) = serde_json::from_slice::<Value>(&p.payload) {
                        merge_bambu_report(&mut state, &json);
                        let _ = client.disconnect().await;
                        return Ok(state);
                    }
                }
                Err(e) => return Err(format!("connection failed: {e}")),
                _ => {}
            }
        }
    };

    tokio::time::timeout(Duration::from_secs(6), probe)
        .await
        .map_err(|_| "timed out waiting for P2S telemetry on port 8883".to_string())?
}

fn parse_opt_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn parse_opt_i32(value: &Value) -> Option<i32> {
    value
        .as_i64()
        .map(|n| n as i32)
        .or_else(|| value.as_u64().map(|n| n as i32))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<i32>().ok()))
}

fn parse_opt_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

fn parse_fan_pct(value: &Value) -> Option<i32> {
    let raw = parse_opt_i32(value)?.clamp(0, 15);
    Some(((raw as f64) * 100.0 / 15.0).round() as i32)
}

fn parse_non_empty_string(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Pure delta-merge parser for Bambu Lab `device/<serial>/report` JSON payloads.
pub fn merge_bambu_report(state: &mut PrinterLiveState, payload: &Value) {
    let Some(print) = payload.get("print") else {
        return;
    };

    state.online = true;
    state.last_seen_at = Some(Utc::now().to_rfc3339());
    state.last_error = None;

    if let Some(v) = print.get("gcode_state").and_then(|v| v.as_str()) {
        state.gcode_state = Some(v.to_string());
    }
    if let Some(v) = print.get("mc_percent").and_then(|v| v.as_i64()) {
        state.mc_percent = Some(v as i32);
    }
    if let Some(v) = print.get("mc_remaining_time").and_then(|v| v.as_i64()) {
        state.mc_remaining_time = Some(v as i32);
    }
    if let Some(v) = print.get("layer_num").and_then(|v| v.as_i64()) {
        state.layer_num = Some(v as i32);
    }
    if let Some(v) = print.get("total_layer_num").and_then(|v| v.as_i64()) {
        state.total_layer_num = Some(v as i32);
    }
    if let Some(v) = print.get("subtask_name").and_then(|v| v.as_str()) {
        state.subtask_name = Some(v.to_string());
    }
    if let Some(v) = print.get("gcode_file").and_then(|v| v.as_str()) {
        state.gcode_file = Some(v.to_string());
    }
    if let Some(v) = print.get("nozzle_temper").and_then(parse_opt_f64) {
        state.nozzle_temper = Some(v);
    }
    if let Some(v) = print.get("nozzle_target_temper").and_then(parse_opt_f64) {
        state.nozzle_target_temper = Some(v);
    }
    if let Some(v) = print.get("bed_temper").and_then(parse_opt_f64) {
        state.bed_temper = Some(v);
    }
    if let Some(v) = print.get("bed_target_temper").and_then(parse_opt_f64) {
        state.bed_target_temper = Some(v);
    }
    if let Some(v) = print.get("chamber_temper").and_then(parse_opt_f64) {
        state.chamber_temper = Some(v);
    }
    if let Some(v) = print.get("cooling_fan_speed").and_then(parse_fan_pct) {
        state.cooling_fan_pct = Some(v);
    }
    if let Some(v) = print.get("big_fan1_speed").and_then(parse_fan_pct) {
        state.aux_fan_pct = Some(v);
    }
    if let Some(v) = print.get("big_fan2_speed").and_then(parse_fan_pct) {
        state.chamber_fan_pct = Some(v);
    }
    if let Some(v) = print.get("spd_lvl").and_then(parse_opt_i32) {
        state.speed_level = Some(v);
    }
    if let Some(v) = print
        .get("nozzle_diameter")
        .and_then(|v| parse_non_empty_string(v).or_else(|| v.as_f64().map(|n| n.to_string())))
    {
        state.nozzle_diameter = Some(v);
    }
    if let Some(v) = print.get("nozzle_type").and_then(parse_non_empty_string) {
        state.nozzle_type = Some(v);
    }
    if let Some(v) = print.get("wifi_signal").and_then(parse_non_empty_string) {
        state.wifi_signal = Some(v);
    }

    if let Some(ams) = print.get("ams") {
        if let Some(tray_now_val) = ams.get("tray_now") {
            let parsed = parse_non_empty_string(tray_now_val)
                .or_else(|| tray_now_val.as_u64().map(|n| n.to_string()))
                .or_else(|| tray_now_val.as_i64().map(|n| n.to_string()));
            state.active_tray_id = parsed.filter(|s| s != "255");
        }

        if let Some(ams_units) = ams.get("ams").and_then(|u| u.as_array()) {
            if let Some(first_unit) = ams_units.first() {
                if let Some(v) = first_unit.get("humidity").and_then(parse_opt_i32) {
                    state.ams_humidity = Some(v);
                }
                if let Some(v) = first_unit.get("humidity_raw").and_then(parse_opt_i32) {
                    state.ams_humidity_raw = Some(v);
                }
                if let Some(v) = first_unit.get("temp").and_then(parse_opt_f64) {
                    state.ams_temp = Some(v);
                }
            }

            let mut trays = Vec::new();
            let mut saw_tray_array = false;
            for unit in ams_units {
                let ams_id = unit
                    .get("id")
                    .and_then(|v| {
                        v.as_str()
                            .and_then(|s| s.parse::<u8>().ok())
                            .or_else(|| v.as_u64().map(|n| n as u8))
                    })
                    .unwrap_or(0);
                let letter = (b'A' + (ams_id % 26)) as char;

                if let Some(raw_trays) = unit.get("tray").and_then(|t| t.as_array()) {
                    saw_tray_array = true;
                    for tray in raw_trays {
                        let Some(material) = tray
                            .get("tray_type")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.trim().is_empty())
                        else {
                            continue;
                        };
                        let tray_id = tray
                            .get("id")
                            .and_then(|v| {
                                v.as_str()
                                    .and_then(|s| s.parse::<u8>().ok())
                                    .or_else(|| v.as_u64().map(|n| n as u8))
                            })
                            .unwrap_or(0);
                        let color_hex = tray
                            .get("tray_color")
                            .and_then(|v| v.as_str())
                            .and_then(normalize_hex_color);
                        let remain_pct = tray
                            .get("remain")
                            .and_then(|v| v.as_i64())
                            .filter(|&r| r >= 0)
                            .map(|r| r as i32);
                        let name = tray
                            .get("tray_sub_brands")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string);

                        trays.push(AmsTray {
                            slot_label: format!("AMS {letter}{}", tray_id + 1),
                            ams_id: Some(ams_id),
                            tray_id,
                            is_external: false,
                            material: material.to_string(),
                            color_hex,
                            remain_pct,
                            name,
                        });
                    }
                }
            }
            if saw_tray_array {
                state.ams_trays = trays;
            }
        }
    }

    if let Some(hms_entries) = print.get("hms").and_then(|v| v.as_array()) {
        state.hms_alerts = hms_entries
            .iter()
            .filter_map(|entry| {
                let attr = entry.get("attr").and_then(parse_opt_u64)?;
                let code = entry.get("code").and_then(parse_opt_u64)?;
                Some(format!("HMS_{attr:08X}_{code:08X}"))
            })
            .collect();
    }

    if let Some(vt) = print.get("vt_tray") {
        if let Some(material) = vt
            .get("tray_type")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            state.external_spool = Some(AmsTray {
                slot_label: "External".to_string(),
                ams_id: None,
                tray_id: 254,
                is_external: true,
                material: material.to_string(),
                color_hex: vt
                    .get("tray_color")
                    .and_then(|v| v.as_str())
                    .and_then(normalize_hex_color),
                remain_pct: vt
                    .get("remain")
                    .and_then(|v| v.as_i64())
                    .filter(|&r| r >= 0)
                    .map(|r| r as i32),
                name: vt
                    .get("tray_sub_brands")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string),
            });
        } else {
            state.external_spool = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_bambu_report_and_ams_trays() {
        let mut state = PrinterLiveState::offline("p1".to_string());
        let report = serde_json::json!({
            "print": {
                "gcode_state": "RUNNING",
                "mc_percent": 42,
                "mc_remaining_time": 65,
                "layer_num": 120,
                "total_layer_num": 300,
                "subtask_name": "Gridfinity Bin",
                "nozzle_temper": 220.5,
                "nozzle_target_temper": 220.0,
                "bed_temper": 60.0,
                "bed_target_temper": 60.0,
                "chamber_temper": 34.5,
                "cooling_fan_speed": "15",
                "big_fan1_speed": 9,
                "big_fan2_speed": "0",
                "spd_lvl": 2,
                "nozzle_diameter": "0.4",
                "nozzle_type": "hardened_steel",
                "wifi_signal": "-54dBm",
                "ams": {
                    "tray_now": "0",
                    "ams": [{
                        "id": "0",
                        "humidity": "4",
                        "humidity_raw": "12",
                        "temp": "27.8",
                        "tray": [
                            { "id": "0", "tray_type": "PLA", "tray_color": "000000FF", "remain": 75, "tray_sub_brands": "PLA Basic" },
                            { "id": "1", "tray_type": "" },
                            { "id": "2", "tray_type": "PETG", "tray_color": "FF5500FF", "remain": 40 }
                        ]
                    }]
                },
                "vt_tray": {
                    "tray_type": "TPU",
                    "tray_color": "00AAFFFF",
                    "remain": 100
                },
                "hms": [
                    { "attr": 0x0300_0D00, "code": 0x0001_0003 }
                ]
            }
        });

        merge_bambu_report(&mut state, &report);
        assert!(state.online);
        assert_eq!(state.gcode_state.as_deref(), Some("RUNNING"));
        assert_eq!(state.mc_percent, Some(42));
        assert_eq!(state.nozzle_temper, Some(220.5));
        assert_eq!(state.nozzle_target_temper, Some(220.0));
        assert_eq!(state.bed_temper, Some(60.0));
        assert_eq!(state.bed_target_temper, Some(60.0));
        assert_eq!(state.chamber_temper, Some(34.5));
        assert_eq!(state.cooling_fan_pct, Some(100));
        assert_eq!(state.aux_fan_pct, Some(60));
        assert_eq!(state.chamber_fan_pct, Some(0));
        assert_eq!(state.speed_level, Some(2));
        assert_eq!(state.nozzle_diameter.as_deref(), Some("0.4"));
        assert_eq!(state.nozzle_type.as_deref(), Some("hardened_steel"));
        assert_eq!(state.wifi_signal.as_deref(), Some("-54dBm"));
        assert_eq!(state.ams_humidity, Some(4));
        assert_eq!(state.ams_humidity_raw, Some(12));
        assert_eq!(state.ams_temp, Some(27.8));
        assert_eq!(state.active_tray_id.as_deref(), Some("0"));
        assert_eq!(state.hms_alerts, vec!["HMS_03000D00_00010003"]);
        assert_eq!(state.ams_trays.len(), 2);
        assert_eq!(state.ams_trays[0].slot_label, "AMS A1");
        assert_eq!(state.ams_trays[0].color_hex.as_deref(), Some("#000000"));
        assert_eq!(state.ams_trays[1].slot_label, "AMS A3");
        assert_eq!(state.ams_trays[1].material, "PETG");
        assert_eq!(
            state.external_spool.as_ref().map(|t| t.material.as_str()),
            Some("TPU")
        );

        // Partial delta updates progress without wiping telemetry or AMS trays
        let delta = serde_json::json!({ "print": { "mc_percent": 43, "layer_num": 121 } });
        merge_bambu_report(&mut state, &delta);
        assert_eq!(state.mc_percent, Some(43));
        assert_eq!(state.layer_num, Some(121));
        assert_eq!(state.nozzle_target_temper, Some(220.0));
        assert_eq!(state.bed_target_temper, Some(60.0));
        assert_eq!(state.cooling_fan_pct, Some(100));
        assert_eq!(state.aux_fan_pct, Some(60));
        assert_eq!(state.chamber_fan_pct, Some(0));
        assert_eq!(state.speed_level, Some(2));
        assert_eq!(state.nozzle_diameter.as_deref(), Some("0.4"));
        assert_eq!(state.nozzle_type.as_deref(), Some("hardened_steel"));
        assert_eq!(state.wifi_signal.as_deref(), Some("-54dBm"));
        assert_eq!(state.ams_humidity, Some(4));
        assert_eq!(state.ams_humidity_raw, Some(12));
        assert_eq!(state.ams_temp, Some(27.8));
        assert_eq!(state.active_tray_id.as_deref(), Some("0"));
        assert_eq!(state.hms_alerts, vec!["HMS_03000D00_00010003"]);
        assert_eq!(state.ams_trays.len(), 2);

        // AMS humidity/temp delta without tray list preserves trays; tray_now=255 clears active tray
        let ams_delta = serde_json::json!({
            "print": {
                "cooling_fan_speed": 12,
                "ams": { "tray_now": "255", "ams": [{ "id": "0", "humidity": 5, "temp": 29.0 }] }
            }
        });
        merge_bambu_report(&mut state, &ams_delta);
        assert_eq!(state.cooling_fan_pct, Some(80));
        assert_eq!(state.ams_humidity, Some(5));
        assert_eq!(state.ams_humidity_raw, Some(12));
        assert_eq!(state.ams_temp, Some(29.0));
        assert_eq!(state.active_tray_id, None);
        assert_eq!(state.ams_trays.len(), 2);

        // External spool active via numeric tray_now, and empty hms clears alerts
        let ext_and_clear = serde_json::json!({
            "print": {
                "ams": { "tray_now": 254 },
                "hms": []
            }
        });
        merge_bambu_report(&mut state, &ext_and_clear);
        assert_eq!(state.active_tray_id.as_deref(), Some("254"));
        assert!(state.hms_alerts.is_empty());

        // Empty tray_now clears active tray
        let empty_tray = serde_json::json!({ "print": { "ams": { "tray_now": "" } } });
        merge_bambu_report(&mut state, &empty_tray);
        assert_eq!(state.active_tray_id, None);
    }

    #[test]
    fn parses_and_preserves_ams_humidity_raw() {
        let mut state = PrinterLiveState::offline("p1".to_string());
        assert_eq!(state.ams_humidity_raw, None);

        // String value including "0"
        let zero_report = serde_json::json!({
            "print": { "ams": { "ams": [{ "id": "0", "humidity_raw": "0" }] } }
        });
        merge_bambu_report(&mut state, &zero_report);
        assert_eq!(state.ams_humidity_raw, Some(0));

        // Integer value updates humidity_raw
        let int_report = serde_json::json!({
            "print": { "ams": { "ams": [{ "id": "0", "humidity_raw": 58 }] } }
        });
        merge_bambu_report(&mut state, &int_report);
        assert_eq!(state.ams_humidity_raw, Some(58));

        // Empty string, non-numeric string, or null preserves existing humidity_raw
        for invalid in [
            serde_json::json!(""),
            serde_json::json!("n/a"),
            serde_json::Value::Null,
        ] {
            let report = serde_json::json!({
                "print": { "ams": { "ams": [{ "id": "0", "humidity_raw": invalid }] } }
            });
            merge_bambu_report(&mut state, &report);
            assert_eq!(state.ams_humidity_raw, Some(58));
        }
    }

    #[test]
    fn tracker_emits_start_on_entering_active_states_and_dedups_repeated_ticks() {
        let mut tracker = JobTransitionTracker::default();
        assert_eq!(
            tracker.observe(Some("IDLE"), None, None),
            JobTransitionResult::default()
        );
        assert_eq!(
            tracker.observe(Some("PREPARE"), Some("Widget.3mf"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        // Repeated PREPARE / RUNNING with same signature does not re-emit
        assert_eq!(
            tracker.observe(Some("PREPARE"), Some("Widget.3mf"), None),
            JobTransitionResult::default()
        );
        assert_eq!(
            tracker.observe(Some("RUNNING"), Some("Widget"), None),
            JobTransitionResult::default()
        );

        // New job starting from IDLE -> RUNNING
        let mut tracker = JobTransitionTracker::default();
        assert_eq!(
            tracker.observe(Some("IDLE"), None, None),
            JobTransitionResult::default()
        );
        assert_eq!(
            tracker.observe(Some("RUNNING"), Some("Bracket"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );

        // FINISH -> PREPARE
        assert_eq!(
            tracker.observe(Some("FINISH"), Some("Bracket"), None),
            JobTransitionResult {
                try_start: false,
                try_finish: true,
            }
        );
        assert_eq!(
            tracker.observe(Some("PREPARE"), Some("SecondPart"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );

        // FAILED -> RUNNING
        assert_eq!(
            tracker.observe(Some("FAILED"), Some("SecondPart"), None),
            JobTransitionResult::default()
        );
        assert_eq!(
            tracker.observe(Some("RUNNING"), Some("ThirdPart"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );

        // None -> RUNNING on startup/reconnect
        let mut reconnect = JobTransitionTracker::default();
        assert_eq!(
            reconnect.observe(Some("RUNNING"), Some("InFlight"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
    }

    #[test]
    fn tracker_handles_delayed_name_on_prepare_and_pause_resume() {
        let mut tracker = JobTransitionTracker::default();

        // Empty name in PREPARE skips start, then RUNNING with new name triggers once
        assert_eq!(
            tracker.observe(Some("PREPARE"), Some("   "), None),
            JobTransitionResult::default()
        );
        assert_eq!(
            tracker.observe(
                Some("RUNNING"),
                Some("fit_test_coupon_v5_fast_P2S_PLA.3mf"),
                Some("/data/Metadata/plate_1.gcode"),
            ),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        assert_eq!(
            tracker.observe(
                Some("RUNNING"),
                Some("fit_test_coupon_v5_fast_P2S_PLA.3mf"),
                Some("/data/Metadata/plate_1.gcode"),
            ),
            JobTransitionResult::default()
        );

        // PREPARE with stale name -> RUNNING with new name triggers once for the new signature
        let mut delayed = JobTransitionTracker::default();
        assert_eq!(
            delayed.observe(Some("PREPARE"), Some("OldJob"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        assert_eq!(
            delayed.observe(Some("RUNNING"), Some("NewJob"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        assert_eq!(
            delayed.observe(Some("RUNNING"), Some("NewJob"), None),
            JobTransitionResult::default()
        );

        // PAUSE -> RUNNING with same signature does not re-emit start
        assert_eq!(
            delayed.observe(Some("PAUSE"), Some("NewJob"), None),
            JobTransitionResult::default()
        );
        assert_eq!(
            delayed.observe(Some("RUNNING"), Some("NewJob"), None),
            JobTransitionResult::default()
        );
    }

    #[test]
    fn tracker_preserves_finish_rules_and_resets_signature_across_runs() {
        // None -> FINISH, IDLE -> FINISH, FAILED -> FINISH do not emit finish
        for initial in [None, Some("IDLE"), Some("FAILED")] {
            let mut tracker = JobTransitionTracker::default();
            if let Some(state) = initial {
                assert_eq!(
                    tracker.observe(Some(state), Some("Job"), None),
                    JobTransitionResult::default()
                );
            }
            assert_eq!(
                tracker.observe(Some("FINISH"), Some("Job"), None),
                JobTransitionResult::default()
            );
        }

        // PREPARE -> FINISH emits finish
        let mut prep_finish = JobTransitionTracker::default();
        assert_eq!(
            prep_finish.observe(Some("PREPARE"), Some("Job"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        assert_eq!(
            prep_finish.observe(Some("FINISH"), Some("Job"), None),
            JobTransitionResult {
                try_start: false,
                try_finish: true,
            }
        );

        // RUNNING -> FINISH -> IDLE -> PREPARE with same filename re-emits start
        let mut multi_run = JobTransitionTracker::default();
        assert_eq!(
            multi_run.observe(Some("RUNNING"), Some("Repeatable.3mf"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
        assert_eq!(
            multi_run.observe(Some("FINISH"), Some("Repeatable.3mf"), None),
            JobTransitionResult {
                try_start: false,
                try_finish: true,
            }
        );
        assert_eq!(
            multi_run.observe(Some("IDLE"), Some("Repeatable.3mf"), None),
            JobTransitionResult::default()
        );
        assert_eq!(
            multi_run.observe(Some("PREPARE"), Some("Repeatable.3mf"), None),
            JobTransitionResult {
                try_start: true,
                try_finish: false,
            }
        );
    }
}
