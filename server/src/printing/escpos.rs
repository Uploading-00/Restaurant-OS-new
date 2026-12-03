//! ESC/POS receipt & ticket builders (Phase 4).
//!
//! Raw thermal-printer byte streams. Text is encoded CP1256 when the target
//! printer codepage is Arabic (default), falling back to plain ASCII for
//! numbers — money and counts always print LTR regardless of UI language.

pub const ESC: u8 = 0x1b;
pub const GS: u8 = 0x1d;

/// Glyph width per line at the configured character size (Font A 12×24,
/// default 42 columns for 80 mm paper).
const LINE_WIDTH: usize = 42;

/// Encode text into CP1256 bytes (Arabic codepage common on ESC/POS clones).
pub fn cp1256(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| {
            let code = c as u32;
            if code < 0x80 {
                code as u8
            } else {
                cp1256_char(c)
            }
        })
        .collect()
}

/// Latin-1 style mapping for the Arabic block used by CP1256.
fn cp1256_char(c: char) -> u8 {
    match c {
        '،' => 0xC1,
        'ء' => 0xC2,
        'آ' => 0xC3,
        'أ' => 0xC4,
        'ؤ' => 0xC5,
        'إ' => 0xC6,
        'ئ' => 0xC7,
        'ا' => 0xC8,
        'ب' => 0xC9,
        'ة' => 0xCA,
        'ت' => 0xCB,
        'ث' => 0xCC,
        'ج' => 0xCD,
        'ح' => 0xCE,
        'خ' => 0xCF,
        'د' => 0xD0,
        'ذ' => 0xD1,
        'ر' => 0xD2,
        'ز' => 0xD3,
        'س' => 0xD4,
        'ش' => 0xD5,
        'ص' => 0xD6,
        'ض' => 0xD7,
        'ط' => 0xD8,
        'ظ' => 0xD9,
        'ع' => 0xDA,
        'غ' => 0xDB,
        'ـ' => 0xDC,
        'ف' => 0xE0,
        'ق' => 0xE1,
        'ك' => 0xE2,
        'ل' => 0xE3,
        'م' => 0xE4,
        'ن' => 0xE5,
        'ه' => 0xE6,
        'و' => 0xE7,
        'ى' => 0xE8,
        'ي' => 0xE9,
        'ً' => 0xF0,
        'ٌ' => 0xF1,
        'ٍ' => 0xF2,
        'َ' => 0xF3,
        'ُ' => 0xF4,
        'ِ' => 0xF5,
        'ّ' => 0xF6,
        _ => b'?',
    }
}

pub struct Builder {
    buf: Vec<u8>,
}

impl Default for Builder {
    fn default() -> Self {
        Self::new()
    }
}

impl Builder {
    pub fn new() -> Builder {
        // ESC @  — initialize; ESC t 26 — select CP1256 (many ESC/POS clones)
        Builder {
            buf: vec![ESC, b'@', ESC, b't', 26u8],
        }
    }

    pub fn align(mut self, mode: u8) -> Builder {
        self.buf.extend_from_slice(&[ESC, b'a', mode]);
        self
    }

    pub fn bold(mut self, on: bool) -> Builder {
        self.buf
            .extend_from_slice(&[ESC, b'E', if on { 1 } else { 0 }]);
        self
    }

    /// Double width+height (headings / totals).
    pub fn double(mut self, on: bool) -> Builder {
        let n = if on { 0x11 } else { 0x00 };
        self.buf.extend_from_slice(&[GS, b'!', n]);
        self
    }

    pub fn text(mut self, s: &str) -> Builder {
        self.buf.extend_from_slice(&cp1256(s));
        self
    }

    pub fn line_feed(mut self) -> Builder {
        self.buf.push(b'\n');
        self
    }

    /// Left column + right column padded to LINE_WIDTH.
    pub fn kv(self, left: &str, right: &str) -> Builder {
        let width = LINE_WIDTH.saturating_sub(right.chars().count());
        self.text(&format!("{:<width$}", left, width = width))
            .text(right)
            .line_feed()
    }

    pub fn separator(self, ch: char) -> Builder {
        let line: String = std::iter::repeat_n(ch, LINE_WIDTH).collect();
        self.text(&line).line_feed()
    }

    /// GS V — full cut (ESC/POS clones accept it on port 9100).
    pub fn cut(mut self) -> Vec<u8> {
        self.buf.extend_from_slice(&[GS, b'V', 66u8, 0u8]);
        self.buf
    }
}

/// Receipt payload (invoice print / reprint).
pub struct ReceiptData {
    pub restaurant_name: String,
    pub invoice_number: String,
    pub issue_date: chrono::DateTime<chrono::Utc>,
    pub cashier: String,
    pub order_number: i64,
    pub table_name: Option<String>,
    pub items: Vec<(String, i32, String, String)>, // name, qty, unit, total
    pub subtotal: String,
    pub discount: String,
    pub tax: String,
    pub total: String,
    pub payments: Vec<(String, String)>, // method, amount
    pub currency: String,
    pub footer: String,
}

pub fn build_receipt(d: &ReceiptData) -> Vec<u8> {
    let mut b = Builder::new();
    b = b
        .align(1)
        .double(true)
        .bold(true)
        .text(&d.restaurant_name)
        .double(false)
        .bold(false)
        .line_feed()
        .align(0);
    b = b.kv("Invoice", &d.invoice_number);
    b = b.kv("Date", &d.issue_date.format("%Y-%m-%d %H:%M").to_string());
    b = b.kv("Cashier", &d.cashier);
    b = b.kv("Order", &format!("#{}", d.order_number));
    if let Some(t) = &d.table_name {
        b = b.kv("Table", t);
    }
    b = b.separator('-');
    for (name, qty, unit, total) in &d.items {
        b = b.kv(&format!("{} x{}", truncate(name, 28), qty), total);
        if unit != "0.00" {
            b = b.text(&format!("   @ {} {}", unit, d.currency)).line_feed();
        }
    }
    b = b.separator('-');
    b = b.kv("Subtotal", &d.subtotal);
    if d.discount != "0.00" {
        b = b.kv("Discount", &d.discount);
    }
    b = b.kv("Tax", &d.tax);
    b = b.align(0).double(true).bold(true);
    b = b.kv("TOTAL", &format!("{} {}", d.total, d.currency));
    b = b.double(false).bold(false).separator('-');
    for (method, amount) in &d.payments {
        b = b.kv(&format!("Paid ({method})"), amount);
    }
    b = b
        .align(1)
        .text(&d.footer)
        .line_feed()
        .line_feed()
        .line_feed();
    b.cut()
}

/// Kitchen ticket payload (printed in the station when the ticket fires).
pub struct TicketData {
    pub ticket_number: i64,
    pub order_number: i64,
    pub station: String,
    pub table_name: Option<String>,
    pub order_type: String,
    pub sent_at: chrono::DateTime<chrono::Utc>,
    pub items: Vec<(String, i32, Option<String>)>, // name, qty, notes
}

pub fn build_kitchen_ticket(d: &TicketData) -> Vec<u8> {
    let mut b = Builder::new();
    b = b
        .align(1)
        .double(true)
        .bold(true)
        .text(&format!("KITCHEN #{}", d.ticket_number))
        .double(false)
        .line_feed()
        .align(0);
    b = b.kv("Order", &format!("#{}", d.order_number));
    b = b.kv("Station", &d.station);
    b = b.kv(
        "Type",
        if d.order_type == "takeaway" {
            "TAKEAWAY"
        } else {
            "DINE-IN"
        },
    );
    if let Some(t) = &d.table_name {
        b = b.kv("Table", t);
    }
    b = b.kv("Time", &d.sent_at.format("%H:%M").to_string());
    b = b.separator('=');
    for (name, qty, notes) in &d.items {
        b = b.align(0).double(true).bold(true);
        b = b.kv(&format!("{qty} x"), &truncate(name, 30));
        b = b.double(false).bold(false);
        if let Some(n) = notes {
            if !n.is_empty() {
                b = b.text(&format!("   ** {n}")).line_feed();
            }
        }
    }
    b = b
        .align(0)
        .separator('=')
        .line_feed()
        .line_feed()
        .line_feed();
    b.cut()
}

/// Generic report sheet (X/Z) — text-only rows.
pub struct ReportData {
    pub title: String,
    pub restaurant_name: String,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub rows: Vec<(String, String)>,
    pub footer: String,
}

pub fn build_report_sheet(d: &ReportData) -> Vec<u8> {
    let mut b = Builder::new();
    b = b
        .align(1)
        .double(true)
        .bold(true)
        .text(&d.title)
        .double(false)
        .line_feed()
        .text(&d.restaurant_name)
        .line_feed()
        .align(0);
    b = b.kv(
        "Generated",
        &d.generated_at.format("%Y-%m-%d %H:%M").to_string(),
    );
    b = b.separator('=');
    for (k, v) in &d.rows {
        b = b.kv(k, v);
    }
    b = b
        .separator('=')
        .align(1)
        .text(&d.footer)
        .line_feed()
        .line_feed()
        .line_feed();
    b.cut()
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('.');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_starts_with_init_and_ends_with_cut() {
        let bytes = build_receipt(&ReceiptData {
            restaurant_name: "Showake".into(),
            invoice_number: "INV-2026-000001".into(),
            issue_date: chrono::Utc::now(),
            cashier: "owner".into(),
            order_number: 21,
            table_name: Some("طاولة 1".into()),
            items: vec![("برجر لحم".into(), 1, "45.00".into(), "45.00".into())],
            subtotal: "45.00".into(),
            discount: "0.00".into(),
            tax: "0.00".into(),
            total: "45.00".into(),
            payments: vec![("cash".into(), "45.00".into())],
            currency: "SAR".into(),
            footer: "شكراً لزيارتكم".into(),
        });
        assert_eq!(&bytes[0..3], &[ESC, b'@', ESC]);
        assert!(bytes.ends_with(&[GS, b'V', 66u8, 0u8]));
    }

    #[test]
    fn arabic_maps_to_cp1256() {
        assert_eq!(cp1256("ا"), vec![0xC8]);
        assert_eq!(cp1256("A"), vec![b'A']);
    }
}
