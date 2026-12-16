//! Geometry parse/format helpers (WKT/WKB/GeoJSON).

use ace_core::Value;

use super::hex::format_hex_spaced;

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedGeometry {
    Point(f64, f64),
    LineString(Vec<(f64, f64)>),
    Polygon(Vec<Vec<(f64, f64)>>),
    MultiPoint(Vec<(f64, f64)>),
    MultiLineString(Vec<Vec<(f64, f64)>>),
    MultiPolygon(Vec<Vec<Vec<(f64, f64)>>>),
    GeometryCollection(Vec<ParsedGeometry>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GeometryStats {
    pub kind_label: &'static str,
    pub point_count: usize,
    pub part_count: usize,
    pub bbox: Option<(f64, f64, f64, f64)>,
}

impl ParsedGeometry {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Point(..) => "POINT",
            Self::LineString(..) => "LINESTRING",
            Self::Polygon(..) => "POLYGON",
            Self::MultiPoint(..) => "MULTIPOINT",
            Self::MultiLineString(..) => "MULTILINESTRING",
            Self::MultiPolygon(..) => "MULTIPOLYGON",
            Self::GeometryCollection(..) => "GEOMETRYCOLLECTION",
        }
    }

    pub fn stats(&self) -> GeometryStats {
        let mut points = Vec::new();
        self.collect_points(&mut points);
        let bbox = if points.is_empty() {
            None
        } else {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(x, y) in &points {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
            Some((min_x, min_y, max_x, max_y))
        };
        let part_count = match self {
            Self::Point(..) => 1,
            Self::LineString(..) => 1,
            Self::Polygon(rings) => rings.len(),
            Self::MultiPoint(pts) => pts.len(),
            Self::MultiLineString(lines) => lines.len(),
            Self::MultiPolygon(polys) => polys.len(),
            Self::GeometryCollection(items) => items.len(),
        };
        GeometryStats {
            kind_label: self.kind_label(),
            point_count: points.len(),
            part_count,
            bbox,
        }
    }

    fn collect_points(&self, out: &mut Vec<(f64, f64)>) {
        match self {
            Self::Point(x, y) => out.push((*x, *y)),
            Self::LineString(pts) | Self::MultiPoint(pts) => out.extend_from_slice(pts),
            Self::Polygon(rings) | Self::MultiLineString(rings) => {
                for r in rings {
                    out.extend_from_slice(r);
                }
            }
            Self::MultiPolygon(polys) => {
                for p in polys {
                    for r in p {
                        out.extend_from_slice(r);
                    }
                }
            }
            Self::GeometryCollection(items) => {
                for item in items {
                    item.collect_points(out);
                }
            }
        }
    }
}

pub fn looks_like_geometry_text(trimmed: &str) -> bool {
    let upper = trimmed.to_ascii_uppercase();
    upper.starts_with("POINT")
        || upper.starts_with("LINESTRING")
        || upper.starts_with("POLYGON")
        || upper.starts_with("MULTIPOINT")
        || upper.starts_with("MULTILINESTRING")
        || upper.starts_with("MULTIPOLYGON")
        || upper.starts_with("GEOMETRYCOLLECTION")
        || upper.starts_with("SRID=")
}

/// Extract editable WKT/native text, optional SRID, and parsed geometry from any cell value
/// (supports MySQL 4-byte-SRID+WKB, standard WKB/EWKB, PostGIS hex EWKB, EWKT, WKT, PG native).
pub fn extract_geometry_from_value(
    value: &Value,
) -> (String, Option<u32>, Option<ParsedGeometry>) {
    match value {
        Value::Null => (String::new(), None, None),
        Value::Bytes(bytes) => {
            if let Ok((srid, geom)) = parse_wkb_or_mysql_geom(bytes) {
                let wkt = geometry_to_wkt(&geom);
                return (wkt, srid, Some(geom));
            }
            (format_hex_spaced(bytes), None, None)
        }
        Value::String(s) => {
            let trimmed = s.trim();
            // PostGIS often returns hex-encoded EWKB strings (e.g. `0101000020E6100000...`).
            if trimmed.len() >= 18
                && trimmed.len().is_multiple_of(2)
                && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
            {
                if let Ok(raw) = ::hex::decode(trimmed) {
                    if let Ok((srid, geom)) = parse_wkb_or_mysql_geom(&raw) {
                        return (geometry_to_wkt(&geom), srid, Some(geom));
                    }
                }
            }
            if let Ok((srid, geom)) = parse_geometry_text(trimmed) {
                let clean_wkt = if trimmed.to_ascii_uppercase().starts_with("SRID=") {
                    geometry_to_wkt(&geom)
                } else {
                    trimmed.to_string()
                };
                return (clean_wkt, srid, Some(geom));
            }
            if let Ok(geom) = geojson_to_geometry(trimmed) {
                return (geometry_to_wkt(&geom), None, Some(geom));
            }
            (trimmed.to_string(), None, None)
        }
        Value::Json(j) => {
            let raw = j.to_string();
            if let Ok(geom) = geojson_to_geometry(&raw) {
                return (geometry_to_wkt(&geom), None, Some(geom));
            }
            (raw, None, None)
        }
        other => (other.to_string(), None, None),
    }
}

/// Parse WKB / EWKB or MySQL internal geometry binary (`[u32 LE srid][WKB]`).
pub fn parse_wkb_or_mysql_geom(bytes: &[u8]) -> Result<(Option<u32>, ParsedGeometry), String> {
    // Try standard WKB/EWKB first (byte order 0 = BE, 1 = LE).
    if let Ok((srid, geom, consumed)) = parse_wkb_at(bytes, 0) {
        if consumed == bytes.len() {
            return Ok((srid, geom));
        }
    }
    // Try MySQL internal format: 4-byte little-endian SRID followed by standard WKB.
    if bytes.len() >= 9 {
        let srid = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        if let Ok((inner_srid, geom, consumed)) = parse_wkb_at(bytes, 4) {
            if consumed == bytes.len() {
                let final_srid = inner_srid.or(if srid > 0 { Some(srid) } else { None });
                return Ok((final_srid, geom));
            }
        }
    }
    Err("Not a recognized WKB / EWKB / MySQL geometry payload".into())
}

fn parse_wkb_at(bytes: &[u8], mut pos: usize) -> Result<(Option<u32>, ParsedGeometry, usize), String> {
    if pos >= bytes.len() {
        return Err("Unexpected end of WKB".into());
    }
    let byte_order = bytes[pos];
    pos += 1;
    let le = match byte_order {
        0 => false,
        1 => true,
        _ => return Err("Invalid WKB byte order".into()),
    };

    let read_u32 = |p: &mut usize| -> Result<u32, String> {
        if *p + 4 > bytes.len() {
            return Err("Unexpected EOF reading u32".into());
        }
        let arr: [u8; 4] = bytes[*p..*p + 4].try_into().unwrap();
        *p += 4;
        Ok(if le {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        })
    };

    let read_f64 = |p: &mut usize| -> Result<f64, String> {
        if *p + 8 > bytes.len() {
            return Err("Unexpected EOF reading f64".into());
        }
        let arr: [u8; 8] = bytes[*p..*p + 8].try_into().unwrap();
        *p += 8;
        Ok(if le {
            f64::from_le_bytes(arr)
        } else {
            f64::from_be_bytes(arr)
        })
    };

    let raw_type = read_u32(&mut pos)?;
    let has_srid = (raw_type & 0x2000_0000) != 0;
    let has_z = (raw_type & 0x8000_0000) != 0;
    let has_m = (raw_type & 0x4000_0000) != 0;
    let stripped_type = raw_type & 0x0FFF_FFFF;
    let (base_type, iso_dims) = if stripped_type >= 3000 {
        (stripped_type - 3000, 4usize)
    } else if stripped_type >= 2000 {
        (stripped_type - 2000, 3usize)
    } else if stripped_type >= 1000 {
        (stripped_type - 1000, 3usize)
    } else {
        (
            stripped_type,
            2 + usize::from(has_z) + usize::from(has_m),
        )
    };
    let srid = if has_srid {
        Some(read_u32(&mut pos)?)
    } else {
        None
    };

    let read_point = |p: &mut usize| -> Result<(f64, f64), String> {
        let x = read_f64(p)?;
        let y = read_f64(p)?;
        for _ in 2..iso_dims {
            let _ = read_f64(p)?;
        }
        Ok((x, y))
    };

    let read_point_ring = |p: &mut usize| -> Result<Vec<(f64, f64)>, String> {
        let count = read_u32(p)? as usize;
        if count > 1_000_000 {
            return Err("WKB point count too large".into());
        }
        let mut pts = Vec::with_capacity(count);
        for _ in 0..count {
            pts.push(read_point(p)?);
        }
        Ok(pts)
    };

    let geom = match base_type {
        1 => {
            let (x, y) = read_point(&mut pos)?;
            ParsedGeometry::Point(x, y)
        }
        2 => ParsedGeometry::LineString(read_point_ring(&mut pos)?),
        3 => {
            let ring_count = read_u32(&mut pos)? as usize;
            if ring_count > 100_000 {
                return Err("WKB ring count too large".into());
            }
            let mut rings = Vec::with_capacity(ring_count);
            for _ in 0..ring_count {
                rings.push(read_point_ring(&mut pos)?);
            }
            ParsedGeometry::Polygon(rings)
        }
        4 => {
            let count = read_u32(&mut pos)? as usize;
            let mut pts = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::Point(x, y) = sub {
                    pts.push((x, y));
                }
            }
            ParsedGeometry::MultiPoint(pts)
        }
        5 => {
            let count = read_u32(&mut pos)? as usize;
            let mut lines = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::LineString(pts) = sub {
                    lines.push(pts);
                }
            }
            ParsedGeometry::MultiLineString(lines)
        }
        6 => {
            let count = read_u32(&mut pos)? as usize;
            let mut polys = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::Polygon(rings) = sub {
                    polys.push(rings);
                }
            }
            ParsedGeometry::MultiPolygon(polys)
        }
        7 => {
            let count = read_u32(&mut pos)? as usize;
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                items.push(sub);
            }
            ParsedGeometry::GeometryCollection(items)
        }
        _ => return Err(format!("Unsupported WKB geometry type {base_type}")),
    };

    Ok((srid, geom, pos))
}

/// Parse WKT, EWKT (`SRID=...;...`), or PostgreSQL native geometry text (`(x,y)`, `((x1,y1),(x2,y2))`, `<(x,y),r>`).
pub fn parse_geometry_text(input: &str) -> Result<(Option<u32>, ParsedGeometry), String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Empty geometry".into());
    }

    // Handle EWKT prefix `SRID=4326;...`
    let (srid, body) = if let Some(rest) = trimmed
        .strip_prefix("SRID=")
        .or_else(|| trimmed.strip_prefix("srid="))
    {
        if let Some((num, geom_str)) = rest.split_once(';') {
            let parsed = num
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("Invalid SRID '{num}'"))?;
            (Some(parsed), geom_str.trim())
        } else {
            return Err("Missing ';' after SRID prefix".into());
        }
    } else {
        (None, trimmed)
    };

    // Native PostgreSQL geometric literals: `(x,y)`, `<(x,y),r>`, `[(x1,y1),(x2,y2)]`, `((x1,y1),...)`
    if body.starts_with('(') || body.starts_with('[') || body.starts_with('<') {
        if let Ok(geom) = parse_pg_native_geometry(body) {
            return Ok((srid, geom));
        }
    }

    let mut parser = WktParser::new(body);
    let geom = parser.parse_geometry()?;
    parser.skip_ws();
    if !parser.is_eof() {
        return Err(format!("Unexpected trailing text near '{}'", parser.rest()));
    }
    Ok((srid, geom))
}

fn parse_pg_native_geometry(body: &str) -> Result<ParsedGeometry, String> {
    // Circle: `<(x,y),r>` -> approximate as 32-vertex polygon for preview
    if let Some(inner) = body.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        if let Some((pt_str, r_str)) = inner.rsplit_once(',') {
            let (cx, cy) = parse_pg_pair(pt_str.trim())?;
            let r: f64 = r_str.trim().parse().map_err(|_| "Invalid circle radius")?;
            let mut ring = Vec::with_capacity(33);
            for i in 0..=32 {
                let angle = (i as f64 / 32.0) * std::f64::consts::TAU;
                ring.push((cx + r * angle.cos(), cy + r * angle.sin()));
            }
            return Ok(ParsedGeometry::Polygon(vec![ring]));
        }
    }

    // Open path / lseg: `[(x1,y1),(x2,y2),...]`
    if let Some(inner) = body.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let pts = parse_pg_pair_list(inner)?;
        if pts.len() >= 2 {
            return Ok(ParsedGeometry::LineString(pts));
        }
    }

    // Single point `(x,y)`
    if let Ok((x, y)) = parse_pg_pair(body) {
        return Ok(ParsedGeometry::Point(x, y));
    }

    // Box `(x1,y1),(x2,y2)`
    let pts = parse_pg_pair_list(body)?;
    if pts.len() == 2 {
        let (x1, y1) = pts[0];
        let (x2, y2) = pts[1];
        return Ok(ParsedGeometry::Polygon(vec![vec![
            (x1, y1),
            (x2, y1),
            (x2, y2),
            (x1, y2),
            (x1, y1),
        ]]));
    }

    // Polygon / closed path `((x1,y1),(x2,y2),...)`
    if let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let mut poly_pts = parse_pg_pair_list(inner)?;
        if poly_pts.len() >= 3 {
            if poly_pts.first() != poly_pts.last() {
                poly_pts.push(poly_pts[0]);
            }
            return Ok(ParsedGeometry::Polygon(vec![poly_pts]));
        }
    }

    Err("Unrecognized PostgreSQL native geometry".into())
}

fn parse_pg_pair(s: &str) -> Result<(f64, f64), String> {
    let inner = s
        .strip_prefix('(')
        .and_then(|v| v.strip_suffix(')'))
        .ok_or_else(|| "Expected (x,y)".to_string())?;
    let (a, b) = inner
        .split_once(',')
        .ok_or_else(|| "Expected comma in (x,y)".to_string())?;
    if a.contains('(') || b.contains('(') {
        return Err("Nested pair".into());
    }
    let x: f64 = a.trim().parse().map_err(|_| "Invalid x")?;
    let y: f64 = b.trim().parse().map_err(|_| "Invalid y")?;
    Ok((x, y))
}

fn parse_pg_pair_list(s: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut pts = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            ')' => {
                if depth == 0 {
                    return Err("Unmatched ')'".into());
                }
                depth -= 1;
                if depth == 0 {
                    if let Some(st) = start.take() {
                        pts.push(parse_pg_pair(&s[st..=i])?);
                    }
                }
            }
            _ => {}
        }
    }
    if pts.is_empty() {
        return Err("No coordinate pairs found".into());
    }
    Ok(pts)
}

struct WktParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> WktParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.rest().chars().next()
    }

    fn expect_char(&mut self, expected: char) -> Result<(), String> {
        self.skip_ws();
        match self.rest().chars().next() {
            Some(c) if c == expected => {
                self.pos += c.len_utf8();
                Ok(())
            }
            other => Err(format!(
                "Expected '{expected}', found {}",
                other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
            )),
        }
    }

    fn read_word(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_ascii_alphabetic() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("Expected geometry type near '{}'", self.rest()));
        }
        Ok(self.src[start..self.pos].to_ascii_uppercase())
    }

    fn read_number(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E') {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("Expected number near '{}'", self.rest()));
        }
        self.src[start..self.pos]
            .parse::<f64>()
            .map_err(|_| format!("Invalid number '{}'", &self.src[start..self.pos]))
    }

    fn skip_optional_zm(&mut self) {
        let saved = self.pos;
        if let Ok(w) = self.read_word() {
            if !matches!(w.as_str(), "Z" | "M" | "ZM") {
                self.pos = saved;
            }
        } else {
            self.pos = saved;
        }
    }

    fn try_consume_empty(&mut self) -> bool {
        let saved = self.pos;
        if let Ok(w) = self.read_word() {
            if w == "EMPTY" {
                return true;
            }
        }
        self.pos = saved;
        false
    }

    fn read_coord(&mut self) -> Result<(f64, f64), String> {
        let x = self.read_number()?;
        let y = self.read_number()?;
        // Consume optional Z / M dimensions gracefully.
        while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '-' || c == '+' || c == '.') {
            let _ = self.read_number()?;
        }
        Ok((x, y))
    }

    fn read_coord_list(&mut self) -> Result<Vec<(f64, f64)>, String> {
        self.expect_char('(')?;
        let mut pts = Vec::new();
        loop {
            pts.push(self.read_coord()?);
            match self.peek() {
                Some(',') => {
                    self.expect_char(',')?;
                }
                Some(')') => {
                    self.expect_char(')')?;
                    break;
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ')', found {}",
                        other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
                    ));
                }
            }
        }
        Ok(pts)
    }

    fn read_ring_list(&mut self) -> Result<Vec<Vec<(f64, f64)>>, String> {
        self.expect_char('(')?;
        let mut rings = Vec::new();
        loop {
            rings.push(self.read_coord_list()?);
            match self.peek() {
                Some(',') => {
                    self.expect_char(',')?;
                }
                Some(')') => {
                    self.expect_char(')')?;
                    break;
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ')', found {}",
                        other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
                    ));
                }
            }
        }
        Ok(rings)
    }

    fn parse_geometry(&mut self) -> Result<ParsedGeometry, String> {
        let kind = self.read_word()?;
        self.skip_optional_zm();
        match kind.as_str() {
            "POINT" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPoint(Vec::new()));
                }
                self.expect_char('(')?;
                let (x, y) = self.read_coord()?;
                self.expect_char(')')?;
                Ok(ParsedGeometry::Point(x, y))
            }
            "LINESTRING" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::LineString(Vec::new()));
                }
                Ok(ParsedGeometry::LineString(self.read_coord_list()?))
            }
            "POLYGON" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::Polygon(Vec::new()));
                }
                Ok(ParsedGeometry::Polygon(self.read_ring_list()?))
            }
            "MULTIPOINT" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPoint(Vec::new()));
                }
                self.expect_char('(')?;
                let mut pts = Vec::new();
                loop {
                    if self.peek() == Some('(') {
                        self.expect_char('(')?;
                        let pt = self.read_coord()?;
                        self.expect_char(')')?;
                        pts.push(pt);
                    } else {
                        pts.push(self.read_coord()?);
                    }
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in MULTIPOINT".into()),
                    }
                }
                Ok(ParsedGeometry::MultiPoint(pts))
            }
            "MULTILINESTRING" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiLineString(Vec::new()));
                }
                Ok(ParsedGeometry::MultiLineString(self.read_ring_list()?))
            }
            "MULTIPOLYGON" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPolygon(Vec::new()));
                }
                self.expect_char('(')?;
                let mut polys = Vec::new();
                loop {
                    polys.push(self.read_ring_list()?);
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in MULTIPOLYGON".into()),
                    }
                }
                Ok(ParsedGeometry::MultiPolygon(polys))
            }
            "GEOMETRYCOLLECTION" | "GEOMCOLLECTION" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::GeometryCollection(Vec::new()));
                }
                self.expect_char('(')?;
                let mut items = Vec::new();
                loop {
                    items.push(self.parse_geometry()?);
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in GEOMETRYCOLLECTION".into()),
                    }
                }
                Ok(ParsedGeometry::GeometryCollection(items))
            }
            other => Err(format!("Unsupported WKT geometry type '{other}'")),
        }
    }
}

fn fmt_coord((x, y): (f64, f64)) -> String {
    format!("{x} {y}")
}

fn fmt_ring(pts: &[(f64, f64)]) -> String {
    let body = pts
        .iter()
        .map(|&p| fmt_coord(p))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({body})")
}

pub fn geometry_to_wkt(geom: &ParsedGeometry) -> String {
    match geom {
        ParsedGeometry::Point(x, y) => format!("POINT({x} {y})"),
        ParsedGeometry::LineString(pts) => {
            if pts.is_empty() {
                "LINESTRING EMPTY".into()
            } else {
                format!("LINESTRING{}", fmt_ring(pts))
            }
        }
        ParsedGeometry::Polygon(rings) => {
            if rings.is_empty() {
                "POLYGON EMPTY".into()
            } else {
                let body = rings.iter().map(|r| fmt_ring(r)).collect::<Vec<_>>().join(", ");
                format!("POLYGON({body})")
            }
        }
        ParsedGeometry::MultiPoint(pts) => {
            if pts.is_empty() {
                "MULTIPOINT EMPTY".into()
            } else {
                let body = pts
                    .iter()
                    .map(|&(x, y)| format!("({x} {y})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("MULTIPOINT({body})")
            }
        }
        ParsedGeometry::MultiLineString(lines) => {
            if lines.is_empty() {
                "MULTILINESTRING EMPTY".into()
            } else {
                let body = lines.iter().map(|l| fmt_ring(l)).collect::<Vec<_>>().join(", ");
                format!("MULTILINESTRING({body})")
            }
        }
        ParsedGeometry::MultiPolygon(polys) => {
            if polys.is_empty() {
                "MULTIPOLYGON EMPTY".into()
            } else {
                let body = polys
                    .iter()
                    .map(|rings| {
                        let inner = rings.iter().map(|r| fmt_ring(r)).collect::<Vec<_>>().join(", ");
                        format!("({inner})")
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("MULTIPOLYGON({body})")
            }
        }
        ParsedGeometry::GeometryCollection(items) => {
            if items.is_empty() {
                "GEOMETRYCOLLECTION EMPTY".into()
            } else {
                let body = items
                    .iter()
                    .map(geometry_to_wkt)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("GEOMETRYCOLLECTION({body})")
            }
        }
    }
}

pub fn geometry_to_geojson(geom: &ParsedGeometry) -> serde_json::Value {
    let pt_json = |(x, y): (f64, f64)| serde_json::json!([x, y]);
    let ring_json = |pts: &[(f64, f64)]| {
        serde_json::Value::Array(pts.iter().copied().map(pt_json).collect())
    };
    match geom {
        ParsedGeometry::Point(x, y) => serde_json::json!({
            "type": "Point",
            "coordinates": [x, y]
        }),
        ParsedGeometry::LineString(pts) => serde_json::json!({
            "type": "LineString",
            "coordinates": ring_json(pts)
        }),
        ParsedGeometry::Polygon(rings) => serde_json::json!({
            "type": "Polygon",
            "coordinates": rings.iter().map(|r| ring_json(r)).collect::<Vec<_>>()
        }),
        ParsedGeometry::MultiPoint(pts) => serde_json::json!({
            "type": "MultiPoint",
            "coordinates": ring_json(pts)
        }),
        ParsedGeometry::MultiLineString(lines) => serde_json::json!({
            "type": "MultiLineString",
            "coordinates": lines.iter().map(|l| ring_json(l)).collect::<Vec<_>>()
        }),
        ParsedGeometry::MultiPolygon(polys) => serde_json::json!({
            "type": "MultiPolygon",
            "coordinates": polys
                .iter()
                .map(|rings| rings.iter().map(|r| ring_json(r)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        }),
        ParsedGeometry::GeometryCollection(items) => serde_json::json!({
            "type": "GeometryCollection",
            "geometries": items.iter().map(geometry_to_geojson).collect::<Vec<_>>()
        }),
    }
}

pub fn geojson_to_geometry(raw: &str) -> Result<ParsedGeometry, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    geojson_value_to_geometry(&val)
}

fn geojson_value_to_geometry(val: &serde_json::Value) -> Result<ParsedGeometry, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "GeoJSON must be an object".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GeoJSON missing 'type'".to_string())?;
    if ty == "Feature" {
        let geom = obj
            .get("geometry")
            .ok_or_else(|| "GeoJSON Feature missing 'geometry'".to_string())?;
        return geojson_value_to_geometry(geom);
    }
    let parse_pt = |v: &serde_json::Value| -> Result<(f64, f64), String> {
        let arr = v
            .as_array()
            .ok_or_else(|| "Expected coordinate array".to_string())?;
        if arr.len() < 2 {
            return Err("Coordinate needs at least [x, y]".into());
        }
        let x = arr[0].as_f64().ok_or_else(|| "Invalid x coordinate".to_string())?;
        let y = arr[1].as_f64().ok_or_else(|| "Invalid y coordinate".to_string())?;
        Ok((x, y))
    };
    let parse_ring = |v: &serde_json::Value| -> Result<Vec<(f64, f64)>, String> {
        let arr = v
            .as_array()
            .ok_or_else(|| "Expected coordinate list".to_string())?;
        arr.iter().map(parse_pt).collect()
    };
    let coords = obj.get("coordinates");
    match ty {
        "Point" => {
            let (x, y) = parse_pt(coords.ok_or("Missing coordinates")?)?;
            Ok(ParsedGeometry::Point(x, y))
        }
        "LineString" => Ok(ParsedGeometry::LineString(parse_ring(
            coords.ok_or("Missing coordinates")?,
        )?)),
        "Polygon" => {
            let rings = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("Polygon coordinates must be array")?
                .iter()
                .map(parse_ring)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::Polygon(rings))
        }
        "MultiPoint" => Ok(ParsedGeometry::MultiPoint(parse_ring(
            coords.ok_or("Missing coordinates")?,
        )?)),
        "MultiLineString" => {
            let lines = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("MultiLineString coordinates must be array")?
                .iter()
                .map(parse_ring)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::MultiLineString(lines))
        }
        "MultiPolygon" => {
            let polys = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("MultiPolygon coordinates must be array")?
                .iter()
                .map(|poly| {
                    poly.as_array()
                        .ok_or_else(|| "Polygon must be array".to_string())?
                        .iter()
                        .map(parse_ring)
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::MultiPolygon(polys))
        }
        "GeometryCollection" => {
            let items = obj
                .get("geometries")
                .and_then(|v| v.as_array())
                .ok_or("GeometryCollection missing 'geometries'")?
                .iter()
                .map(geojson_value_to_geometry)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::GeometryCollection(items))
        }
        other => Err(format!("Unsupported GeoJSON type '{other}'")),
    }
}


