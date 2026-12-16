//! Specialized field-editor helpers for JSON, BLOB/Hex, Image, and Geometry values.
//!
//! Pure data inspection, formatting, parsing, and conversion logic lives here so it
//! stays thoroughly unit-tested and cleanly decoupled from GPUI modal rendering.

mod geometry;
mod hex;
mod image;
mod json;
mod mode;

pub use geometry::*;
pub use hex::*;
pub use image::*;
pub use json::*;
pub use mode::*;

#[cfg(test)]
mod tests {
    use super::*;
    use ace_core::Value;
    use ace_sql::CellWriteValue;

    #[test]
    fn detects_modes_from_value_and_column_type() {
        assert_eq!(
            detect_field_editor_mode(&Value::String(r#"{"a":1}"#.into()), Some("text")),
            FieldEditorMode::Json
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Null, Some("jsonb")),
            FieldEditorMode::Json
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Bytes(vec![1, 2, 3]), Some("blob")),
            FieldEditorMode::Hex
        );
        // 1x1 minimal PNG header
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&16u32.to_be_bytes());
        png.extend_from_slice(&32u32.to_be_bytes());
        assert_eq!(
            detect_field_editor_mode(&Value::Bytes(png), Some("longblob")),
            FieldEditorMode::Image
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Null, Some("geometry")),
            FieldEditorMode::Geometry
        );
        assert_eq!(
            detect_field_editor_mode(&Value::String("POINT(1 2)".into()), None),
            FieldEditorMode::Geometry
        );
    }

    #[test]
    fn json_format_minify_sort_and_inspect() {
        let raw = r#"{"b":2,"a":{"z":true,"c":[1,2,3]}}"#;
        let info = inspect_json(raw);
        assert!(info.valid);
        assert_eq!(info.kind, Some("Object"));
        assert_eq!(info.entries, Some(2));
        assert_eq!(info.depth, 3);

        let sorted = sort_json_keys(raw).unwrap();
        let a_pos = sorted.find("\"a\"").unwrap();
        let b_pos = sorted.find("\"b\"").unwrap();
        let c_pos = sorted.find("\"c\"").unwrap();
        let z_pos = sorted.find("\"z\"").unwrap();
        assert!(a_pos < b_pos);
        assert!(c_pos < z_pos);

        assert_eq!(minify_json(&sorted).unwrap(), r#"{"a":{"c":[1,2,3],"z":true},"b":2}"#);
        let tree = build_json_tree(raw, 50).unwrap();
        assert!(tree.len() >= 6);
    }

    #[test]
    fn hex_parse_format_and_dump() {
        let bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let spaced = format_hex_spaced(&bytes);
        assert_eq!(spaced, "89 50 4E 47 0D 0A 1A 0A");
        assert_eq!(parse_hex_input(&spaced).unwrap(), bytes);
        assert_eq!(parse_hex_input("0x89504e470d0a1a0a").unwrap(), bytes);
        assert_eq!(parse_hex_input("X'89504E470D0A1A0A'").unwrap(), bytes);
        assert!(parse_hex_input("123").is_err());
        assert!(parse_hex_input("ZZ").is_err());

        let dump = format_hex_dump(&bytes, 1024);
        assert_eq!(dump.len(), 1);
        assert_eq!(dump[0].offset, "00000000");
        assert_eq!(dump[0].ascii, ".PNG....");
    }

    #[test]
    fn detects_png_gif_and_svg_images() {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        let info = detect_image_info(&png).unwrap();
        assert_eq!(info.format, DetectedImageFormat::Png);
        assert_eq!(info.width, Some(640));
        assert_eq!(info.height, Some(480));

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&32u16.to_le_bytes());
        gif.extend_from_slice(&16u16.to_le_bytes());
        let ginfo = detect_image_info(&gif).unwrap();
        assert_eq!(ginfo.format, DetectedImageFormat::Gif);
        assert_eq!(ginfo.width, Some(32));
        assert_eq!(ginfo.height, Some(16));

        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>";
        assert_eq!(detect_image_info(svg).unwrap().format, DetectedImageFormat::Svg);

        // Data URL detection
        let data_url = format!("data:image/png;base64,{}", encode_base64(&png));
        let (extracted, kind) = extract_image_bytes(&Value::String(data_url)).unwrap();
        assert_eq!(extracted, png);
        assert_eq!(kind, ImageStorageKind::DataUrl);
    }

    #[test]
    fn parses_mysql_wkb_ewkt_pg_and_roundtrips_geojson() {
        // MySQL internal format: 4-byte LE SRID (4326) + LE WKB POINT(116.5, 39.25)
        let mut mysql_pt = Vec::new();
        mysql_pt.extend_from_slice(&4326u32.to_le_bytes());
        mysql_pt.push(1u8); // LE
        mysql_pt.extend_from_slice(&1u32.to_le_bytes()); // POINT
        mysql_pt.extend_from_slice(&116.5f64.to_le_bytes());
        mysql_pt.extend_from_slice(&39.25f64.to_le_bytes());

        let (wkt, srid, geom) = extract_geometry_from_value(&Value::Bytes(mysql_pt));
        assert_eq!(wkt, "POINT(116.5 39.25)");
        assert_eq!(srid, Some(4326));
        assert_eq!(geom, Some(ParsedGeometry::Point(116.5, 39.25)));

        // PostGIS hex EWKB POINT(1, 2) with SRID 4326
        let mut ewkb = Vec::new();
        ewkb.push(1u8);
        ewkb.extend_from_slice(&(1u32 | 0x2000_0000).to_le_bytes());
        ewkb.extend_from_slice(&4326u32.to_le_bytes());
        ewkb.extend_from_slice(&1.0f64.to_le_bytes());
        ewkb.extend_from_slice(&2.0f64.to_le_bytes());
        let (wkt2, srid2, _) = extract_geometry_from_value(&Value::String(::hex::encode(ewkb)));
        assert_eq!(wkt2, "POINT(1 2)");
        assert_eq!(srid2, Some(4326));

        // Polygon WKT <-> GeoJSON roundtrip
        let poly_wkt = "POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))";
        let (srid3, poly) = parse_geometry_text(poly_wkt).unwrap();
        assert_eq!(srid3, None);
        let stats = poly.stats();
        assert_eq!(stats.kind_label, "POLYGON");
        assert_eq!(stats.point_count, 5);
        assert_eq!(stats.bbox, Some((0.0, 0.0, 10.0, 10.0)));

        let gj = geometry_to_geojson(&poly).to_string();
        let back = geojson_to_geometry(&gj).unwrap();
        assert_eq!(back, poly);

        // PostgreSQL native box `(0,0),(10,20)`
        let (_, pg_box) = parse_geometry_text("(0,0),(10,20)").unwrap();
        assert_eq!(pg_box.stats().bbox, Some((0.0, 0.0, 10.0, 20.0)));
    }

    #[tokio::test]
    async fn sqlite_roundtrips_json_blob_image_geometry_and_batch_row_updates() {
        use ace_core::ConnectionInfo;
        use ace_driver::query::{CancelToken, QueryOptions};
        use ace_driver::Connection;
        use ace_sql::build_update_row_values;
        use std::sync::Arc;

        let info = ConnectionInfo {
            database: Some(":memory:".into()),
            ..Default::default()
        };
        let conn: Arc<dyn Connection> = Arc::new(
            ace_sqlite::SqliteConnection::connect(&info)
                .await
                .unwrap(),
        );
        conn.execute(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, title TEXT, meta JSON, raw_blob BLOB, shape TEXT)",
            QueryOptions::default(),
            CancelToken::new(),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO items VALUES (1, 'a', '{}', X'0102', 'POINT(0 0)'), (2, 'b', '{}', X'0304', 'POINT(1 1)')",
            QueryOptions::default(),
            CancelToken::new(),
        )
        .await
        .unwrap();

        let dialect = conn.dialect();
        // Minimal PNG signature + IHDR bytes
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&48u32.to_be_bytes());

        // Single-row multi-column update with JSON, PNG BLOB, Geometry WKT, and scalar text
        let sql_row1 = build_update_row_values(
            &dialect,
            "main",
            "items",
            &[
                (
                    "title".into(),
                    CellWriteValue::Scalar {
                        raw: "NULL".into(),
                        column_type: Some("TEXT".into()),
                    },
                ),
                (
                    "meta".into(),
                    CellWriteValue::Json {
                        text: r#"{"tags":["a","b"],"ok":true}"#.into(),
                        column_type: Some("JSON".into()),
                    },
                ),
                ("raw_blob".into(), CellWriteValue::Bytes(png.clone())),
                (
                    "shape".into(),
                    CellWriteValue::Geometry {
                        wkt: "POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))".into(),
                        srid: Some(4326),
                        column_type: Some("TEXT".into()),
                    },
                ),
            ],
            &[("id".into(), Value::I64(1))],
            &[],
        )
        .unwrap();
        conn.execute(&sql_row1, QueryOptions::default(), CancelToken::new())
            .await
            .unwrap();

        // Batch update both rows' meta column
        for row_id in [1i64, 2i64] {
            let batch_sql = build_update_row_values(
                &dialect,
                "main",
                "items",
                &[(
                    "title".into(),
                    CellWriteValue::Scalar {
                        raw: "batch_done".into(),
                        column_type: Some("TEXT".into()),
                    },
                )],
                &[("id".into(), Value::I64(row_id))],
                &[],
            )
            .unwrap();
            conn.execute(&batch_sql, QueryOptions::default(), CancelToken::new())
                .await
                .unwrap();
        }

        let res = conn
            .execute(
                "SELECT id, title, meta, raw_blob, shape FROM items ORDER BY id",
                QueryOptions::default(),
                CancelToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(res.rows.len(), 2);
        assert_eq!(res.rows[0][1], Value::String("batch_done".into()));
        assert_eq!(res.rows[1][1], Value::String("batch_done".into()));
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][2], Some("JSON")),
            FieldEditorMode::Json
        );
        assert_eq!(res.rows[0][3], Value::Bytes(png));
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][3], Some("BLOB")),
            FieldEditorMode::Image
        );
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][4], Some("TEXT")),
            FieldEditorMode::Geometry
        );
    }
}
