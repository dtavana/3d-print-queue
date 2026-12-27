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
use crate::matching::normalize_hex_color;
use crate::models::{AmsTray, PrinterLiveState, PrinterRecord, ServerEvent};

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
                let mut prev_gcode_state: Option<String> = None;

                let subscribe_client = client.clone();
                let r_topic = report_topic.clone();
                let req_topic = request_topic.clone();
                tokio::spawn(async move {
                    if subscribe_client.subscribe(&r_topic, QoS::AtMostOnce).await.is_ok() {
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
                                        let (finished_job, snapshot) = {
                                            let mut map = states.write().await;
                                            let st = map.entry(printer.id.clone()).or_insert_with(|| PrinterLiveState::offline(printer.id.clone()));
                                            merge_bambu_report(st, &json);
                                            let curr = st.gcode_state.clone();
                                            let transitioned_to_finish = matches!(
                                                (prev_gcode_state.as_deref(), curr.as_deref()),
                                                (Some("RUNNING") | Some("PREPARE"), Some("FINISH"))
                                            );
                                            prev_gcode_state = curr;
                                            (
                                                if transitioned_to_finish {
                                                    Some((st.subtask_name.clone(), st.gcode_file.clone()))
                                                } else {
                                                    None
                                                },
                                                st.clone(),
                                            )
                                        };
                                        let _ = events_tx.send(ServerEvent::PrinterState { state: Box::new(snapshot) });
                                        if let Some((subtask, gcode)) = finished_job {
                                            if let Ok(true) = db::record_print_completion(
                                                &pool,
                                                &printer.id,
                                                subtask.as_deref(),
                                                gcode.as_deref(),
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
    if let Some(v) = print.get("nozzle_temper").and_then(|v| v.as_f64()) {
        state.nozzle_temper = Some(v);
    }
    if let Some(v) = print.get("bed_temper").and_then(|v| v.as_f64()) {
        state.bed_temper = Some(v);
    }
    if let Some(v) = print.get("chamber_temper").and_then(|v| v.as_f64()) {
        state.chamber_temper = Some(v);
    }

    if let Some(ams_units) = print
        .get("ams")
        .and_then(|a| a.get("ams"))
        .and_then(|u| u.as_array())
    {
        let mut trays = Vec::new();
        for unit in ams_units {
            let ams_id = unit
                .get("id")
                .and_then(|v| v.as_str().and_then(|s| s.parse::<u8>().ok()).or_else(|| v.as_u64().map(|n| n as u8)))
                .unwrap_or(0);
            let letter = (b'A' + (ams_id % 26)) as char;

            if let Some(raw_trays) = unit.get("tray").and_then(|t| t.as_array()) {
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
                        .and_then(|v| v.as_str().and_then(|s| s.parse::<u8>().ok()).or_else(|| v.as_u64().map(|n| n as u8)))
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
        state.ams_trays = trays;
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
                "bed_temper": 60.0,
                "ams": {
                    "ams": [{
                        "id": "0",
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
                }
            }
        });

        merge_bambu_report(&mut state, &report);
        assert!(state.online);
        assert_eq!(state.gcode_state.as_deref(), Some("RUNNING"));
        assert_eq!(state.mc_percent, Some(42));
        assert_eq!(state.ams_trays.len(), 2);
        assert_eq!(state.ams_trays[0].slot_label, "AMS A1");
        assert_eq!(state.ams_trays[0].color_hex.as_deref(), Some("#000000"));
        assert_eq!(state.ams_trays[1].slot_label, "AMS A3");
        assert_eq!(state.ams_trays[1].material, "PETG");
        assert_eq!(
            state.external_spool.as_ref().map(|t| t.material.as_str()),
            Some("TPU")
        );

        // Partial delta updates progress without wiping AMS trays
        let delta = serde_json::json!({ "print": { "mc_percent": 43, "layer_num": 121 } });
        merge_bambu_report(&mut state, &delta);
        assert_eq!(state.mc_percent, Some(43));
        assert_eq!(state.ams_trays.len(), 2);
    }
}
