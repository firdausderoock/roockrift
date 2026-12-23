//! Minimal XLSX writer for synthetic fixtures and tests (no formatting).
//! Not part of the comparison API; used by tests and the fixture generator.

use std::io::{Cursor, Write};

/// One worksheet cell for the writer.
#[derive(Debug, Clone)]
pub enum XCell {
    S(String),
    N(String),
    B(bool),
    /// Formula expression without `=`, with an optional cached numeric value.
    F(String, Option<String>),
    Blank,
}

pub fn s(v: &str) -> XCell {
    XCell::S(v.into())
}
pub fn n(v: &str) -> XCell {
    XCell::N(v.into())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A sheet as (name, rows); each row is (1-based row number, cells starting at column A or a given column).
pub struct Sheet {
    pub name: String,
    pub rows: Vec<(u32, u32, Vec<XCell>)>,
}

impl Sheet {
    /// Dense sheet starting at A1.
    pub fn dense(name: &str, rows: Vec<Vec<XCell>>) -> Sheet {
        Sheet {
            name: name.into(),
            rows: rows
                .into_iter()
                .enumerate()
                .map(|(i, r)| (i as u32 + 1, 0, r))
                .collect(),
        }
    }
}

pub fn workbook(sheets: &[Sheet]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, body: String| {
        zip.start_file(name, opt).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    for i in 1..=sheets.len() {
        ct.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
    }
    ct.push_str("</Types>");
    put("[Content_Types].xml", ct);
    put("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into());
    let mut wbx = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (i, sh) in sheets.iter().enumerate() {
        let k = i + 1;
        wbx.push_str(&format!(
            r#"<sheet name="{}" sheetId="{k}" r:id="rId{k}"/>"#,
            esc(&sh.name)
        ));
        rels.push_str(&format!(r#"<Relationship Id="rId{k}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{k}.xml"/>"#));
    }
    wbx.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    put("xl/workbook.xml", wbx);
    put("xl/_rels/workbook.xml.rels", rels);
    for (i, sh) in sheets.iter().enumerate() {
        let mut x = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        );
        for (r, start, cells) in &sh.rows {
            x.push_str(&format!(r#"<row r="{r}">"#));
            for (j, c) in cells.iter().enumerate() {
                let rf = crate::cell_ref(*start as usize + j, *r);
                match c {
                    XCell::S(v) => x.push_str(&format!(
                        r#"<c r="{rf}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        esc(v)
                    )),
                    XCell::N(v) => x.push_str(&format!(r#"<c r="{rf}"><v>{v}</v></c>"#)),
                    XCell::B(b) => {
                        x.push_str(&format!(r#"<c r="{rf}" t="b"><v>{}</v></c>"#, u8::from(*b)))
                    }
                    XCell::F(f, v) => x.push_str(&format!(
                        r#"<c r="{rf}"><f>{}</f>{}</c>"#,
                        esc(f),
                        v.as_ref()
                            .map(|v| format!("<v>{v}</v>"))
                            .unwrap_or_default()
                    )),
                    XCell::Blank => {}
                }
            }
            x.push_str("</row>");
        }
        x.push_str("</sheetData></worksheet>");
        put(&format!("xl/worksheets/sheet{}.xml", i + 1), x);
    }
    zip.finish().unwrap().into_inner()
}

/// Deterministic LCG so fixtures are byte-identical across runs and platforms.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn bits(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub fn word(&mut self) -> String {
        (0..8)
            .map(|_| (b'a' + (self.bits() % 26) as u8) as char)
            .collect()
    }
}

/// Header, before rows and after rows.
pub type BenchRows = (Vec<String>, Vec<Vec<String>>, Vec<Vec<String>>);

/// Performance-plan pair: `n` rows, unique text key + nine 8-char fields. The after side is
/// reversed with exactly one field changed on every tenth row.
pub fn bench_rows(n: usize, seed: u64) -> BenchRows {
    let mut rng = Lcg(seed);
    let before: Vec<Vec<String>> = (0..n)
        .map(|i| {
            std::iter::once(format!("K{i:07}"))
                .chain((0..9).map(|_| rng.word()))
                .collect()
        })
        .collect();
    let header = std::iter::once("Key".to_string())
        .chain((1..=9).map(|i| format!("F{i}")))
        .collect();
    let mut after = before.clone();
    for (i, r) in after.iter_mut().enumerate() {
        if i % 10 == 0 {
            // Uppercase never equals the lowercase original.
            r[1 + (i / 10) % 9] = rng.word().to_uppercase();
        }
    }
    after.reverse();
    (header, before, after)
}

pub fn rows_csv(header: &[String], rows: &[Vec<String>]) -> String {
    let mut out = header.join(",") + "\n";
    for r in rows {
        out.push_str(&r.join(","));
        out.push('\n');
    }
    out
}

pub fn rows_xlsx(header: &[String], rows: &[Vec<String>]) -> Vec<u8> {
    let mut all = vec![header.iter().map(|h| s(h)).collect::<Vec<_>>()];
    all.extend(rows.iter().map(|r| r.iter().map(|v| s(v)).collect()));
    workbook(&[Sheet::dense("Data", all)])
}
