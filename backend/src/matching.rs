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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobMatchCandidate {
    pub id: String,
    pub title: String,
    pub stage: String,
    pub printer_id: Option<String>,
    pub filenames: Vec<String>,
    pub plate_names: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobMatchSource {
    Title,
    Filename,
    PlateName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobMatchResult {
    pub item_id: String,
    pub source: JobMatchSource,
}

const KNOWN_MODEL_EXTENSIONS: [&str; 5] = [".3mf", ".gcode", ".stl", ".step", ".stp"];

pub fn normalize_job_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let basename = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
    let mut stem = basename;
    loop {
        let lower = stem.to_ascii_lowercase();
        if let Some(ext) = KNOWN_MODEL_EXTENSIONS.iter().find(|e| lower.ends_with(*e)) {
            stem = &stem[..stem.len() - ext.len()];
        } else {
            break;
        }
    }

    stem.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_generic_plate_name(normalized: &str) -> bool {
    let Some(rest) = normalized.strip_prefix("plate ") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

fn token_match_kind(needle: &str, candidate: &str) -> Option<u8> {
    if needle.is_empty() || candidate.is_empty() {
        return None;
    }
    if needle == candidate {
        Some(0)
    } else if needle.chars().count() >= 3
        && candidate.chars().count() >= 3
        && (needle.contains(candidate) || candidate.contains(needle))
    {
        Some(1)
    } else {
        None
    }
}

type JobMatchKey = (u8, u8, u8, u8, u8);

pub fn match_job_to_item(
    candidates: &[JobMatchCandidate],
    printer_id: &str,
    subtask_name: Option<&str>,
    gcode_file: Option<&str>,
) -> Option<JobMatchResult> {
    let mut needles: Vec<(u8, String)> = Vec::with_capacity(2);
    if let Some(norm) = subtask_name
        .map(normalize_job_token)
        .filter(|s| !s.is_empty())
    {
        needles.push((0, norm));
    }
    if let Some(norm) = gcode_file
        .map(normalize_job_token)
        .filter(|s| !s.is_empty() && !is_generic_plate_name(s))
    {
        needles.push((1, norm));
    }
    if needles.is_empty() {
        return None;
    }

    let mut best: Option<(JobMatchKey, JobMatchResult)> = None;

    for candidate in candidates {
        let printer_affinity_rank: u8 = if candidate.printer_id.as_deref() == Some(printer_id) {
            0
        } else if candidate.printer_id.is_none() {
            1
        } else {
            2
        };
        let stage_rank: u8 = if candidate.stage == "printing" { 0 } else { 1 };

        let title_norm = normalize_job_token(&candidate.title);
        let filename_norms: Vec<String> = candidate
            .filenames
            .iter()
            .map(|f| normalize_job_token(f))
            .filter(|s| !s.is_empty())
            .collect();
        let plate_norms: Vec<String> = candidate
            .plate_names
            .iter()
            .map(|p| normalize_job_token(p))
            .filter(|s| !s.is_empty() && !is_generic_plate_name(s))
            .collect();

        let mut consider = |source: JobMatchSource, source_rank: u8, field_norm: &str| {
            for (needle_rank, needle) in &needles {
                if let Some(match_kind_rank) = token_match_kind(needle, field_norm) {
                    let key = (
                        printer_affinity_rank,
                        stage_rank,
                        source_rank,
                        match_kind_rank,
                        *needle_rank,
                    );
                    if best.as_ref().is_none_or(|(best_key, _)| key < *best_key) {
                        best = Some((
                            key,
                            JobMatchResult {
                                item_id: candidate.id.clone(),
                                source,
                            },
                        ));
                    }
                }
            }
        };

        consider(JobMatchSource::Title, 0, &title_norm);
        for fname_norm in &filename_norms {
            consider(JobMatchSource::Filename, 1, fname_norm);
        }
        for plate_norm in &plate_norms {
            consider(JobMatchSource::PlateName, 2, plate_norm);
        }
    }

    best.map(|(_, result)| result)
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

    fn candidate(
        id: &str,
        title: &str,
        stage: &str,
        printer_id: Option<&str>,
        filenames: &[&str],
        plate_names: &[&str],
    ) -> JobMatchCandidate {
        JobMatchCandidate {
            id: id.to_string(),
            title: title.to_string(),
            stage: stage.to_string(),
            printer_id: printer_id.map(str::to_string),
            filenames: filenames.iter().map(|s| s.to_string()).collect(),
            plate_names: plate_names.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn normalizes_job_tokens_extensions_paths_and_punctuation() {
        assert_eq!(
            normalize_job_token("fit_test_coupon_v5_fast_P2S_PLA.3mf"),
            "fit test coupon v5 fast p2s pla"
        );
        assert_eq!(
            normalize_job_token("Fit-Test Coupon (v5)"),
            "fit test coupon v5"
        );
        assert_eq!(
            normalize_job_token("Gridfinity Bin_plate_1"),
            "gridfinity bin plate 1"
        );
        assert_eq!(
            normalize_job_token("/data/Metadata/plate_1.gcode"),
            "plate 1"
        );
        assert_eq!(normalize_job_token(r"C:\Jobs\foo.gcode.3mf"), "foo");
        assert_eq!(normalize_job_token("  bracket.STEP  "), "bracket");
    }

    #[test]
    fn matches_3mf_filename_when_card_title_is_human_readable() {
        let items = vec![candidate(
            "item-1",
            "Tolerance Gauge",
            "ready",
            None,
            &["fit_test_coupon_v5_fast_P2S_PLA.3mf"],
            &["Plate 1"],
        )];

        for subtask in [
            "fit_test_coupon_v5_fast_P2S_PLA.3mf",
            "fit_test_coupon_v5_fast_P2S_PLA",
            "fit_test_coupon_v5_fast_P2S_PLA_plate_1.gcode.3mf",
        ] {
            let res = match_job_to_item(&items, "p1", Some(subtask), None).unwrap();
            assert_eq!(res.item_id, "item-1");
            assert_eq!(res.source, JobMatchSource::Filename);
        }
    }

    #[test]
    fn matches_custom_plate_name_and_ignores_generic_plates() {
        let items = vec![
            candidate(
                "item-generic",
                "Unrelated Project",
                "ready",
                None,
                &[],
                &["Plate 1", "Plate 2", "Plate 12"],
            ),
            candidate(
                "item-custom",
                "Modular Enclosure",
                "ready",
                None,
                &[],
                &["Plate 1", "Electronics Cover"],
            ),
        ];

        assert!(is_generic_plate_name("plate 1"));
        assert!(is_generic_plate_name("plate 12"));
        assert!(!is_generic_plate_name("gridfinity bin plate 1"));
        assert!(!is_generic_plate_name("electronics cover"));

        // Generic gcode_file alone must not match generic Plate 1
        assert_eq!(
            match_job_to_item(&items, "p1", None, Some("/data/Metadata/plate_1.gcode")),
            None
        );

        // Generic subtask_name must not match generic Plate 1
        assert_eq!(match_job_to_item(&items, "p1", Some("Plate 1"), None), None);

        // Custom plate name matches
        let res = match_job_to_item(&items, "p1", Some("Electronics Cover"), None).unwrap();
        assert_eq!(res.item_id, "item-custom");
        assert_eq!(res.source, JobMatchSource::PlateName);

        // Title containing "plate 1" alongside model name still matches
        let titled = vec![candidate(
            "item-grid",
            "Gridfinity Bin_plate_1",
            "ready",
            None,
            &[],
            &[],
        )];
        let res = match_job_to_item(&titled, "p1", Some("Gridfinity Bin_plate_1"), None).unwrap();
        assert_eq!(res.item_id, "item-grid");
        assert_eq!(res.source, JobMatchSource::Title);
    }

    #[test]
    fn prioritizes_title_over_filename_over_plate_name() {
        let plate_item = candidate(
            "by-plate",
            "Alpha",
            "ready",
            Some("p1"),
            &[],
            &["Widget Bracket"],
        );
        let file_item = candidate(
            "by-file",
            "Beta",
            "ready",
            Some("p1"),
            &["widget_bracket.3mf"],
            &[],
        );
        let title_item = candidate("by-title", "Widget Bracket", "ready", Some("p1"), &[], &[]);

        let res = match_job_to_item(
            &[plate_item.clone(), file_item.clone(), title_item],
            "p1",
            Some("Widget Bracket"),
            None,
        )
        .unwrap();
        assert_eq!(res.item_id, "by-title");
        assert_eq!(res.source, JobMatchSource::Title);

        let res = match_job_to_item(&[plate_item, file_item], "p1", Some("Widget Bracket"), None)
            .unwrap();
        assert_eq!(res.item_id, "by-file");
        assert_eq!(res.source, JobMatchSource::Filename);
    }

    #[test]
    fn prioritizes_printer_affinity_and_printing_stage() {
        let other_printer_printing = candidate(
            "other-printing",
            "Widget Bracket",
            "printing",
            Some("p2"),
            &[],
            &[],
        );
        let unassigned_ready = candidate(
            "unassigned-ready",
            "Widget Bracket",
            "ready",
            None,
            &[],
            &[],
        );
        let target_ready = candidate(
            "target-ready",
            "Other Title",
            "ready",
            Some("p1"),
            &["widget_bracket.3mf"],
            &[],
        );
        let target_printing = candidate(
            "target-printing",
            "Third Title",
            "printing",
            Some("p1"),
            &[],
            &["Widget Bracket"],
        );

        // Reporting printer beats unassigned and other printer; printing beats ready
        let res = match_job_to_item(
            &[
                other_printer_printing.clone(),
                unassigned_ready.clone(),
                target_ready.clone(),
                target_printing,
            ],
            "p1",
            Some("Widget Bracket"),
            None,
        )
        .unwrap();
        assert_eq!(res.item_id, "target-printing");

        // Reporting printer ready beats unassigned & other printer even via filename
        let res = match_job_to_item(
            &[
                other_printer_printing.clone(),
                unassigned_ready.clone(),
                target_ready,
            ],
            "p1",
            Some("Widget Bracket"),
            None,
        )
        .unwrap();
        assert_eq!(res.item_id, "target-ready");

        // Unassigned beats other printer
        let res = match_job_to_item(
            &[other_printer_printing, unassigned_ready],
            "p1",
            Some("Widget Bracket"),
            None,
        )
        .unwrap();
        assert_eq!(res.item_id, "unassigned-ready");
    }

    #[test]
    fn falls_back_to_gcode_file_when_subtask_empty_and_rejects_short_substrings() {
        let items = vec![candidate(
            "item-1",
            "Filament Stand",
            "ready",
            None,
            &["spool_holder_v2.3mf"],
            &[],
        )];

        // Empty or whitespace subtask_name falls back to gcode_file
        let res = match_job_to_item(
            &items,
            "p1",
            Some("   "),
            Some("/data/spool_holder_v2.gcode"),
        )
        .unwrap();
        assert_eq!(res.item_id, "item-1");
        assert_eq!(res.source, JobMatchSource::Filename);

        // Short (< 3 chars) non-exact substring queries must not match
        assert_eq!(match_job_to_item(&items, "p1", Some("sp"), None), None);
        assert_eq!(match_job_to_item(&items, "p1", Some(""), None), None);

        // Exact 2-char match still works if title itself is 2 chars
        let two_char = vec![candidate("item-2", "v2", "ready", None, &[], &[])];
        let res = match_job_to_item(&two_char, "p1", Some("v2"), None).unwrap();
        assert_eq!(res.item_id, "item-2");
    }
}
