use crate::models::{
    AmsMatchSummary, AmsReadiness, AmsTray, ItemFilamentResponse, MatchKind, MatchedFilamentSlot,
};

const EXACT_COLOR_DELTA_E_THRESHOLD: f64 = 18.0;

pub fn normalize_material(raw: &str) -> String {
    let upper = raw.trim().to_ascii_uppercase();
    if upper.contains("PLA-CF") || upper.contains("PLA CF") {
        "PLA-CF".to_string()
    } else if upper.contains("PETG-CF") || upper.contains("PETG CF") {
        "PETG-CF".to_string()
    } else if upper.contains("PA6") || upper.contains("PA-CF") || upper.contains("NYLON") {
        "PA".to_string()
    } else if upper.starts_with("PLA") {
        "PLA".to_string()
    } else if upper.starts_with("PETG") {
        "PETG".to_string()
    } else if upper.starts_with("TPU") {
        "TPU".to_string()
    } else if upper.starts_with("ABS") {
        "ABS".to_string()
    } else if upper.starts_with("ASA") {
        "ASA".to_string()
    } else if upper.starts_with("PVA") {
        "PVA".to_string()
    } else if upper.starts_with("PC") {
        "PC".to_string()
    } else if upper.is_empty() {
        "UNKNOWN".to_string()
    } else {
        upper
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .next()
            .unwrap_or(&upper)
            .to_string()
    }
}

pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{}", trimmed.to_ascii_uppercase()))
    } else if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        // Bambu MQTT tray_color uses RRGGBBAA; strip alpha channel
        Some(format!("#{}", trimmed[..6].to_ascii_uppercase()))
    } else {
        None
    }
}

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let norm = normalize_hex_color(hex)?;
    let r = u8::from_str_radix(&norm[1..3], 16).ok()?;
    let g = u8::from_str_radix(&norm[3..5], 16).ok()?;
    let b = u8::from_str_radix(&norm[5..7], 16).ok()?;
    Some((r, g, b))
}

fn rgb_to_lab(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let linearize = |c: u8| {
        let s = c as f64 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let rl = linearize(r);
    let gl = linearize(g);
    let bl = linearize(b);

    let x = rl * 0.4124564 + gl * 0.3575761 + bl * 0.1804375;
    let y = rl * 0.2126729 + gl * 0.7151522 + bl * 0.0721750;
    let z = rl * 0.0193339 + gl * 0.1191920 + bl * 0.9503041;

    // D65 reference white
    let f = |t: f64| {
        let delta: f64 = 6.0 / 29.0;
        if t > delta.powi(3) {
            t.cbrt()
        } else {
            t / (3.0 * delta * delta) + 4.0 / 29.0
        }
    };
    let fx = f(x / 0.95047);
    let fy = f(y / 1.00000);
    let fz = f(z / 1.08883);

    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

pub fn delta_e_76(hex_a: &str, hex_b: &str) -> Option<f64> {
    let (r1, g1, b1) = parse_hex_rgb(hex_a)?;
    let (r2, g2, b2) = parse_hex_rgb(hex_b)?;
    let (l1, a1, bb1) = rgb_to_lab(r1, g1, b1);
    let (l2, a2, bb2) = rgb_to_lab(r2, g2, b2);
    Some(((l1 - l2).powi(2) + (a1 - a2).powi(2) + (bb1 - bb2).powi(2)).sqrt())
}

pub fn evaluate_item_match(
    required: &[ItemFilamentResponse],
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> AmsMatchSummary {
    if required.is_empty() {
        return AmsMatchSummary {
            status: AmsReadiness::Unspecified,
            matched_slots: Vec::new(),
        };
    }

    let mut available: Vec<&AmsTray> = trays.iter().collect();
    if let Some(ext) = external_spool {
        available.push(ext);
    }

    let mut matched_slots = Vec::with_capacity(required.len());
    let mut has_missing = false;
    let mut has_material_only = false;

    for req in required {
        let req_mat = normalize_material(&req.material);
        let mut best_exact: Option<(&AmsTray, f64)> = None;
        let mut best_material: Option<(&AmsTray, Option<f64>)> = None;

        for tray in &available {
            if normalize_material(&tray.material) != req_mat {
                continue;
            }
            let dist = match (req.color_hex.as_deref(), tray.color_hex.as_deref()) {
                (Some(a), Some(b)) => delta_e_76(a, b),
                _ => None,
            };

            match dist {
                Some(d) if d <= EXACT_COLOR_DELTA_E_THRESHOLD => {
                    if best_exact.map(|(_, prev)| d < prev).unwrap_or(true) {
                        best_exact = Some((tray, d));
                    }
                }
                _ => {
                    let is_better = match best_material {
                        None => true,
                        Some((_, Some(prev))) => dist.map(|d| d < prev).unwrap_or(false),
                        Some((_, None)) => dist.is_some(),
                    };
                    if is_better {
                        best_material = Some((tray, dist));
                    }
                }
            }
        }

        if let Some((tray, d)) = best_exact {
            matched_slots.push(MatchedFilamentSlot {
                filament_id: Some(req.id.clone()),
                material: req.material.clone(),
                color_hex: req.color_hex.clone(),
                match_kind: MatchKind::Exact,
                slot_label: Some(tray.slot_label.clone()),
                matched_color_hex: tray.color_hex.clone(),
                delta_e: Some((d * 10.0).round() / 10.0),
            });
        } else if let Some((tray, d)) = best_material {
            has_material_only = true;
            matched_slots.push(MatchedFilamentSlot {
                filament_id: Some(req.id.clone()),
                material: req.material.clone(),
                color_hex: req.color_hex.clone(),
                match_kind: MatchKind::MaterialOnly,
                slot_label: Some(tray.slot_label.clone()),
                matched_color_hex: tray.color_hex.clone(),
                delta_e: d.map(|v| (v * 10.0).round() / 10.0),
            });
        } else {
            has_missing = true;
            matched_slots.push(MatchedFilamentSlot {
                filament_id: Some(req.id.clone()),
                material: req.material.clone(),
                color_hex: req.color_hex.clone(),
                match_kind: MatchKind::Missing,
                slot_label: None,
                matched_color_hex: None,
                delta_e: None,
            });
        }
    }

    let status = if has_missing {
        AmsReadiness::SwapNeeded
    } else if has_material_only {
        AmsReadiness::ReadyMaterial
    } else {
        AmsReadiness::ReadyExact
    };

    AmsMatchSummary {
        status,
        matched_slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tray(slot: &str, material: &str, color: &str, is_external: bool) -> AmsTray {
        AmsTray {
            slot_label: slot.to_string(),
            ams_id: if is_external { None } else { Some(0) },
            tray_id: 0,
            is_external,
            material: material.to_string(),
            color_hex: normalize_hex_color(color),
            remain_pct: Some(80),
            name: None,
        }
    }

    fn req(material: &str, color: Option<&str>) -> ItemFilamentResponse {
        ItemFilamentResponse {
            id: "f1".to_string(),
            item_id: "i1".to_string(),
            plate_id: None,
            material: material.to_string(),
            color_hex: color.map(str::to_string),
            color_name: None,
            grams: Some(25.0),
            source: "3mf".to_string(),
        }
    }

    #[test]
    fn exact_color_and_material_match() {
        let trays = vec![tray("AMS A1", "PLA Basic", "111111FF", false)];
        let result = evaluate_item_match(&[req("PLA", Some("#151515"))], &trays, None);
        assert_eq!(result.status, AmsReadiness::ReadyExact);
        assert_eq!(
            result.matched_slots[0].slot_label.as_deref(),
            Some("AMS A1")
        );
    }

    #[test]
    fn material_only_when_color_differs() {
        let trays = vec![tray("AMS A2", "PETG", "#FFFFFF", false)];
        let result = evaluate_item_match(&[req("PETG", Some("#FF0000"))], &trays, None);
        assert_eq!(result.status, AmsReadiness::ReadyMaterial);
        assert_eq!(result.matched_slots[0].match_kind, MatchKind::MaterialOnly);
    }

    #[test]
    fn swap_needed_for_missing_material_in_multicolor_print() {
        let trays = vec![tray("AMS A1", "PLA", "#000000", false)];
        let ext = tray("External", "TPU", "#00FF00", true);
        let result = evaluate_item_match(
            &[req("PLA", Some("#000000")), req("ABS", Some("#FFFFFF"))],
            &trays,
            Some(&ext),
        );
        assert_eq!(result.status, AmsReadiness::SwapNeeded);
        assert_eq!(result.matched_slots[0].match_kind, MatchKind::Exact);
        assert_eq!(result.matched_slots[1].match_kind, MatchKind::Missing);
    }

    #[test]
    fn matches_external_spool() {
        let ext = tray("External", "TPU 95A", "#000000", true);
        let result = evaluate_item_match(&[req("TPU", Some("#080808"))], &[], Some(&ext));
        assert_eq!(result.status, AmsReadiness::ReadyExact);
        assert_eq!(
            result.matched_slots[0].slot_label.as_deref(),
            Some("External")
        );
    }

    #[test]
    fn hex_normalizer_strips_bambu_alpha() {
        assert_eq!(normalize_hex_color("ff00aaFF").as_deref(), Some("#FF00AA"));
        assert_eq!(normalize_hex_color("#00ff00").as_deref(), Some("#00FF00"));
        assert_eq!(normalize_hex_color("invalid"), None);
    }
}
