use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::matching::normalize_hex_color;

const MAX_ZIP_ENTRIES: usize = 2000;
const MAX_CONFIG_BYTES: u64 = 10 * 1024 * 1024;
const MAX_THUMBNAIL_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedFilament {
    pub material: String,
    pub color_hex: Option<String>,
    pub grams: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedPlate {
    pub plate_index: i64,
    pub name: String,
    pub thumbnail_filename: Option<String>,
    pub estimated_print_seconds: Option<i64>,
    pub filament_grams: Option<f64>,
    pub filaments: Vec<ParsedFilament>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedThreeMf {
    pub is_sliced: bool,
    pub primary_thumbnail_filename: Option<String>,
    pub total_estimated_seconds: Option<i64>,
    pub plates: Vec<ParsedPlate>,
    pub filaments: Vec<ParsedFilament>,
    #[serde(skip)]
    pub extracted_thumbnails: Vec<(String, Vec<u8>)>,
}

pub fn parse_3mf_bytes(bytes: &[u8], file_id: &str) -> anyhow::Result<ParsedThreeMf> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;

    if archive.len() > MAX_ZIP_ENTRIES {
        anyhow::bail!("3MF archive contains too many entries ({})", archive.len());
    }

    let mut entry_names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        entry_names.push(entry.name()?.to_string());
    }

    let is_sliced = entry_names.iter().any(|name| {
        name.starts_with("Metadata/plate_") && name.to_ascii_lowercase().ends_with(".gcode")
    });

    // Extract plate thumbnails into memory buffers so caller persists via BlobStore
    let mut plate_thumbnails: HashMap<i64, String> = HashMap::new();
    let mut extracted_thumbnails: Vec<(String, Vec<u8>)> = Vec::new();
    let mut fallback_thumb: Option<String> = None;

    for name in &entry_names {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("metadata/plate_") && lower.ends_with(".png") {
            let suffix = &lower["metadata/plate_".len()..lower.len() - 4];
            if let Ok(plate_idx) = suffix.parse::<i64>() {
                let out_name = format!("{file_id}_plate_{plate_idx}.png");
                if let Ok(buf) = read_entry_bytes(&mut archive, name, MAX_THUMBNAIL_BYTES) {
                    plate_thumbnails.insert(plate_idx, out_name.clone());
                    extracted_thumbnails.push((out_name, buf));
                }
            }
        } else if fallback_thumb.is_none()
            && matches!(
                lower.as_str(),
                "metadata/thumbnail.png" | "auxiliaries/.thumbnails/thumbnail_3mf.png"
            )
        {
            let out_name = format!("{file_id}_thumb.png");
            if let Ok(buf) = read_entry_bytes(&mut archive, name, MAX_THUMBNAIL_BYTES) {
                fallback_thumb = Some(out_name.clone());
                extracted_thumbnails.push((out_name, buf));
            }
        }
    }

    let slice_xml =
        read_entry_string(&mut archive, "Metadata/slice_info.config", MAX_CONFIG_BYTES).ok();
    let model_xml = read_entry_string(
        &mut archive,
        "Metadata/model_settings.config",
        MAX_CONFIG_BYTES,
    )
    .ok();
    let project_json = read_entry_string(
        &mut archive,
        "Metadata/project_settings.config",
        MAX_CONFIG_BYTES,
    )
    .ok();

    let mut plates = if let Some(xml) = slice_xml.as_deref() {
        parse_slice_info(xml)
    } else {
        Vec::new()
    };

    let model_plates = model_xml
        .as_deref()
        .map(parse_model_settings)
        .unwrap_or_default();

    if plates.is_empty() && !model_plates.is_empty() {
        plates = model_plates
            .into_iter()
            .map(|(idx, name)| ParsedPlate {
                plate_index: idx,
                name,
                thumbnail_filename: None,
                estimated_print_seconds: None,
                filament_grams: None,
                filaments: Vec::new(),
            })
            .collect();
    } else {
        let names_by_idx: HashMap<i64, String> = model_plates.into_iter().collect();
        for p in &mut plates {
            if let Some(name) = names_by_idx.get(&p.plate_index) {
                if !name.trim().is_empty() {
                    p.name = name.clone();
                }
            }
        }
    }

    if plates.is_empty() && !plate_thumbnails.is_empty() {
        let mut indices: Vec<i64> = plate_thumbnails.keys().copied().collect();
        indices.sort_unstable();
        for idx in indices {
            plates.push(ParsedPlate {
                plate_index: idx,
                name: format!("Plate {idx}"),
                thumbnail_filename: None,
                estimated_print_seconds: None,
                filament_grams: None,
                filaments: Vec::new(),
            });
        }
    }

    for p in &mut plates {
        p.thumbnail_filename = plate_thumbnails.get(&p.plate_index).cloned();
    }
    plates.sort_by_key(|p| p.plate_index);

    let mut item_filaments: Vec<ParsedFilament> = Vec::new();
    for p in &plates {
        for f in &p.filaments {
            merge_filament(&mut item_filaments, f.clone());
        }
    }
    if item_filaments.is_empty() {
        if let Some(json) = project_json.as_deref() {
            item_filaments = parse_project_settings_filaments(json);
        }
    }

    let total_estimated_seconds = {
        let sum: i64 = plates
            .iter()
            .filter_map(|p| p.estimated_print_seconds)
            .sum();
        if sum > 0 {
            Some(sum)
        } else {
            None
        }
    };

    let primary_thumbnail_filename = plates
        .iter()
        .find_map(|p| p.thumbnail_filename.clone())
        .or(fallback_thumb);

    Ok(ParsedThreeMf {
        is_sliced,
        primary_thumbnail_filename,
        total_estimated_seconds,
        plates,
        filaments: item_filaments,
        extracted_thumbnails,
    })
}

fn merge_filament(acc: &mut Vec<ParsedFilament>, next: ParsedFilament) {
    if let Some(existing) = acc
        .iter_mut()
        .find(|f| f.material.eq_ignore_ascii_case(&next.material) && f.color_hex == next.color_hex)
    {
        match (existing.grams, next.grams) {
            (Some(a), Some(b)) => existing.grams = Some(((a + b) * 100.0).round() / 100.0),
            (None, Some(b)) => existing.grams = Some(b),
            _ => {}
        }
    } else {
        acc.push(next);
    }
}

fn read_entry_bytes(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entry_name: &str,
    max_bytes: u64,
) -> anyhow::Result<Vec<u8>> {
    let entry = archive.by_name(entry_name)?;
    if entry.size() > max_bytes {
        anyhow::bail!("archive entry {entry_name} exceeds limit");
    }
    let mut limited = entry.take(max_bytes + 1);
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        anyhow::bail!("archive entry {entry_name} decompressed beyond limit");
    }
    Ok(buf)
}

fn read_entry_string(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entry_name: &str,
    max_bytes: u64,
) -> anyhow::Result<String> {
    let entry = archive.by_name(entry_name)?;
    if entry.size() > max_bytes {
        anyhow::bail!("entry {entry_name} exceeds limit");
    }
    let mut buf = String::new();
    entry.take(max_bytes).read_to_string(&mut buf)?;
    Ok(buf)
}

fn parse_slice_info(xml: &str) -> Vec<ParsedPlate> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut plates = Vec::new();
    let mut current: Option<ParsedPlate> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == "plate" => {
                current = Some(ParsedPlate {
                    plate_index: (plates.len() + 1) as i64,
                    name: format!("Plate {}", plates.len() + 1),
                    thumbnail_filename: None,
                    estimated_print_seconds: None,
                    filament_grams: None,
                    filaments: Vec::new(),
                });
            }
            Ok(Event::Empty(e)) if e.name().as_ref() == "metadata" => {
                if let Some(plate) = current.as_mut() {
                    let mut key = None;
                    let mut value = None;
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            "key" => {
                                key = attr
                                    .normalized_value(XmlVersion::Implicit1_0)
                                    .ok()
                                    .map(|v| v.to_string())
                            }
                            "value" => {
                                value = attr
                                    .normalized_value(XmlVersion::Implicit1_0)
                                    .ok()
                                    .map(|v| v.to_string())
                            }
                            _ => {}
                        }
                    }
                    if let (Some(k), Some(v)) = (key, value) {
                        match k.as_str() {
                            "index" => {
                                if let Ok(idx) = v.parse::<i64>() {
                                    plate.plate_index = idx;
                                    if plate.name.starts_with("Plate ") {
                                        plate.name = format!("Plate {idx}");
                                    }
                                }
                            }
                            "prediction" => plate.estimated_print_seconds = v.parse::<i64>().ok(),
                            "weight" => plate.filament_grams = v.parse::<f64>().ok(),
                            "name" | "plate_name" if !v.trim().is_empty() => plate.name = v,
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) if e.name().as_ref() == "filament" => {
                if let Some(plate) = current.as_mut() {
                    let mut material = None;
                    let mut color_hex = None;
                    let mut grams = None;
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            "type" => {
                                material = attr
                                    .normalized_value(XmlVersion::Implicit1_0)
                                    .ok()
                                    .map(|v| v.to_string())
                            }
                            "color" => {
                                color_hex = attr
                                    .normalized_value(XmlVersion::Implicit1_0)
                                    .ok()
                                    .and_then(|v| normalize_hex_color(&v));
                            }
                            "used_g" => {
                                grams = attr
                                    .normalized_value(XmlVersion::Implicit1_0)
                                    .ok()
                                    .and_then(|v| v.parse::<f64>().ok())
                            }
                            _ => {}
                        }
                    }
                    if let Some(mat) = material.filter(|m| !m.trim().is_empty()) {
                        plate.filaments.push(ParsedFilament {
                            material: mat,
                            color_hex,
                            grams,
                        });
                    }
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == "plate" => {
                if let Some(plate) = current.take() {
                    plates.push(plate);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    plates
}

fn parse_model_settings(xml: &str) -> Vec<(i64, String)> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut plates = Vec::new();
    let mut in_plate = false;
    let mut idx: Option<i64> = None;
    let mut name: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == "plate" => {
                in_plate = true;
                idx = None;
                name = None;
            }
            Ok(Event::Empty(e)) if in_plate && e.name().as_ref() == "metadata" => {
                let mut key = None;
                let mut value = None;
                for attr in e.attributes().flatten() {
                    match attr.key.as_ref() {
                        "key" => {
                            key = attr
                                .normalized_value(XmlVersion::Implicit1_0)
                                .ok()
                                .map(|v| v.to_string())
                        }
                        "value" => {
                            value = attr
                                .normalized_value(XmlVersion::Implicit1_0)
                                .ok()
                                .map(|v| v.to_string())
                        }
                        _ => {}
                    }
                }
                if let (Some(k), Some(v)) = (key, value) {
                    match k.as_str() {
                        "plater_id" => idx = v.parse::<i64>().ok(),
                        "plater_name" if !v.trim().is_empty() => name = Some(v),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == "plate" => {
                if let Some(plate_idx) = idx {
                    plates.push((
                        plate_idx,
                        name.take().unwrap_or_else(|| format!("Plate {plate_idx}")),
                    ));
                }
                in_plate = false;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    plates
}

fn parse_project_settings_filaments(json: &str) -> Vec<ParsedFilament> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let types = val
        .get("filament_type")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let colors = val
        .get("filament_colour")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for (i, t) in types.iter().enumerate() {
        let Some(mat) = t.as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let color_hex = colors
            .get(i)
            .and_then(|c| c.as_str())
            .and_then(normalize_hex_color);
        merge_filament(
            &mut out,
            ParsedFilament {
                material: mat.to_string(),
                color_hex,
                grams: None,
            },
        );
    }
    out
}

#[cfg(test)]
pub(crate) use tests::build_sample_sliced_3mf;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn build_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();
            for (name, bytes) in files {
                w.start_file(*name, opts).unwrap();
                w.write_all(bytes).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    pub(crate) fn build_sample_sliced_3mf() -> Vec<u8> {
        let slice_info = r##"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <plate>
    <metadata key="index" value="1"/>
    <metadata key="prediction" value="5400"/>
    <metadata key="weight" value="42.5"/>
    <filament id="1" type="PLA" color="#112233" used_g="30.0"/>
    <filament id="2" type="PETG" color="#FFFFFF" used_g="12.5"/>
  </plate>
</config>"##;

        let model_settings = r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <plate>
    <metadata key="plater_id" value="1"/>
    <metadata key="plater_name" value="Main Bracket"/>
  </plate>
</config>"#;

        build_zip(&[
            ("Metadata/slice_info.config", slice_info.as_bytes()),
            ("Metadata/model_settings.config", model_settings.as_bytes()),
            ("Metadata/plate_1.png", b"\x89PNG\r\n\x1a\nfake"),
            ("Metadata/plate_1.gcode", b"G28\n"),
        ])
    }

    #[test]
    fn parses_sliced_3mf_with_plate_thumbnail_and_filaments() {
        let bytes = build_sample_sliced_3mf();

        let parsed = parse_3mf_bytes(&bytes, "abc").unwrap();
        assert!(parsed.is_sliced);
        assert_eq!(parsed.total_estimated_seconds, Some(5400));
        assert_eq!(parsed.plates.len(), 1);
        assert_eq!(parsed.plates[0].name, "Main Bracket");
        assert_eq!(parsed.plates[0].filament_grams, Some(42.5));
        assert_eq!(
            parsed.plates[0].thumbnail_filename.as_deref(),
            Some("abc_plate_1.png")
        );
        assert_eq!(parsed.extracted_thumbnails.len(), 1);
        assert_eq!(parsed.extracted_thumbnails[0].0, "abc_plate_1.png");
        assert!(parsed.extracted_thumbnails[0].1.starts_with(b"\x89PNG"));
        assert_eq!(parsed.filaments.len(), 2);
        assert_eq!(parsed.filaments[0].material, "PLA");
        assert_eq!(parsed.filaments[0].color_hex.as_deref(), Some("#112233"));
    }

    #[test]
    fn parses_unsliced_prepare_3mf() {
        let model_settings = r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <plate><metadata key="plater_id" value="1"/><metadata key="plater_name" value="Lid"/></plate>
  <plate><metadata key="plater_id" value="2"/><metadata key="plater_name" value="Base"/></plate>
</config>"#;

        let project_settings = r##"{
  "filament_type": ["PETG", "TPU"],
  "filament_colour": ["#FF5500", "#000000"]
}"##;

        let bytes = build_zip(&[
            ("Metadata/model_settings.config", model_settings.as_bytes()),
            (
                "Metadata/project_settings.config",
                project_settings.as_bytes(),
            ),
            ("Metadata/thumbnail.png", b"\x89PNG\r\n\x1a\nthumb"),
        ]);

        let parsed = parse_3mf_bytes(&bytes, "unsliced").unwrap();
        assert!(!parsed.is_sliced);
        assert_eq!(parsed.plates.len(), 2);
        assert_eq!(parsed.plates[0].name, "Lid");
        assert_eq!(parsed.plates[1].name, "Base");
        assert_eq!(
            parsed.primary_thumbnail_filename.as_deref(),
            Some("unsliced_thumb.png")
        );
        assert_eq!(parsed.extracted_thumbnails.len(), 1);
        assert_eq!(parsed.filaments.len(), 2);
        assert_eq!(parsed.filaments[0].material, "PETG");
        assert_eq!(parsed.filaments[1].material, "TPU");
    }
}
