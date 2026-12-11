//! Reads supplier price lists from Excel workbooks into [`ImportRow`]s.
//!
//! Every sheet with a recognisable description column is read; the header row decides which
//! column is which, matched case-insensitively against the names the price lists use.

use std::path::Path;

use anyhow::{bail, Context as _, Result};
use calamine::{open_workbook_auto, Data, Reader as _};
use vassl_tools_core::ImportRow;

/// Header names for each field, in order of preference.
mod columns {
    pub const SKU: &[&str] = &["SKU", "Item Code", "Code"];
    pub const NAME: &[&str] = &[
        "Product Description",
        "Item Description",
        "Description",
        "Product",
        "Name",
    ];
    pub const CATEGORY: &[&str] = &["Type", "Category"];
    pub const MODEL: &[&str] = &["Model #", "Model Number", "Model"];
    pub const PART: &[&str] = &["Part Number", "Part #", "Part#"];
    pub const DUTY: &[&str] = &["Duty %", "Duty"];
    pub const MARKUP: &[&str] = &["Markup %", "Markup", "MU"];
    pub const COST: &[&str] = &["Cost Price USD", "Unit Cost USD", "Cost Price", "Cost"];
    pub const CURRENCY: &[&str] = &["Currency"];
    pub const SUPPLIER: &[&str] = &["Manufacturer/ Vendor", "Manufacturer", "Supplier", "Vendor"];
    pub const UNIT: &[&str] = &["Unit", "UOM"];
}

/// Used when a row leaves these blank.
pub const DEFAULT_MARKUP: f64 = 30.0;
pub const DEFAULT_UNIT: &str = "pcs";
pub const DEFAULT_CURRENCY: &str = "USD";

/// A spreadsheet cell, reduced to what the importer cares about.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
}

impl Cell {
    fn text(&self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
            Self::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => {
                Some(format!("{number:.0}"))
            }
            Self::Number(number) => Some(number.to_string()),
            Self::Empty => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(text) => text
                .trim()
                .trim_end_matches('%')
                .replace([',', '$'], "")
                .trim()
                .parse()
                .ok(),
            Self::Empty => None,
        }
        .filter(|number: &f64| number.is_finite())
    }
}

impl From<&Data> for Cell {
    fn from(data: &Data) -> Self {
        match data {
            Data::String(text) => Self::Text(text.clone()),
            Data::Float(number) => Self::Number(*number),
            #[allow(clippy::cast_precision_loss)]
            Data::Int(number) => Self::Number(*number as f64),
            Data::Bool(flag) => Self::Text(flag.to_string()),
            Data::DateTime(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => {
                Self::Text(data.to_string())
            }
            Data::Error(_) | Data::Empty => Self::Empty,
        }
    }
}

/// Reads every sheet of the workbook at `path` (`.xlsx`, `.xls` or `.ods`).
pub fn read_workbook(path: &Path) -> Result<Vec<ImportRow>> {
    let mut workbook =
        open_workbook_auto(path).with_context(|| format!("Could not open {}", path.display()))?;
    let mut rows = Vec::new();
    for name in workbook.sheet_names() {
        // A sheet that cannot be read (a chart sheet, say) is simply not a price list.
        let Ok(range) = workbook.worksheet_range(&name) else {
            continue;
        };
        let grid: Vec<Vec<Cell>> = range
            .rows()
            .map(|row| row.iter().map(Cell::from).collect())
            .collect();
        rows.extend(read_sheet(&name, &grid));
    }
    if rows.is_empty() {
        bail!(
            "No products found. Each sheet needs a header row with a column named one of: {}.",
            columns::NAME.join(", ")
        );
    }
    Ok(rows)
}

/// Finds the first of `names` among `headers`, ignoring case and surrounding spaces.
fn column(headers: &[String], names: &[&str]) -> Option<usize> {
    names.iter().find_map(|name| {
        headers
            .iter()
            .position(|header| header.eq_ignore_ascii_case(name.trim()))
    })
}

/// Reads one sheet whose first row holds the headers. A sheet without a description column
/// yields nothing; rows without a description are skipped as blank.
pub fn read_sheet(sheet: &str, grid: &[Vec<Cell>]) -> Vec<ImportRow> {
    let Some((header_row, body)) = grid.split_first() else {
        return Vec::new();
    };
    let headers: Vec<String> = header_row
        .iter()
        .map(|cell| cell.text().unwrap_or_default())
        .collect();
    let Some(name_col) = column(&headers, columns::NAME) else {
        return Vec::new();
    };
    let col = |names| column(&headers, names);
    let (sku, category, model, part) = (
        col(columns::SKU),
        col(columns::CATEGORY),
        col(columns::MODEL),
        col(columns::PART),
    );
    let (duty, markup, cost, currency, supplier, unit) = (
        col(columns::DUTY),
        col(columns::MARKUP),
        col(columns::COST),
        col(columns::CURRENCY),
        col(columns::SUPPLIER),
        col(columns::UNIT),
    );

    body.iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let cell = |col: Option<usize>| col.and_then(|col| row.get(col));
            let text = |col: Option<usize>| cell(col).and_then(Cell::text);
            let number = |col: Option<usize>| cell(col).and_then(Cell::number);
            let name = text(Some(name_col))?;
            Some(ImportRow {
                // Spreadsheet rows count from 1, and the header is row 1.
                source: format!("{sheet}!{}", index + 2),
                sku: text(sku),
                name,
                category: text(category).or_else(|| Some(sheet.trim().to_owned())),
                model_number: text(model),
                part_number: text(part),
                duty_percent: number(duty).map_or(0.0, as_percent),
                markup_percent: number(markup)
                    .map(as_percent)
                    .filter(|markup| *markup > 0.0)
                    .unwrap_or(DEFAULT_MARKUP),
                cost: number(cost).filter(|cost| *cost >= 0.0),
                currency: text(currency).unwrap_or_else(|| DEFAULT_CURRENCY.to_owned()),
                supplier: text(supplier),
                unit: text(unit).unwrap_or_else(|| DEFAULT_UNIT.to_owned()),
            })
        })
        .collect()
}

/// Spreadsheets hold percentages either as `42.5` or, formatted as percent, as `0.425`.
/// Values below 1 are read as the latter.
fn as_percent(value: f64) -> f64 {
    if value > 0.0 && value < 1.0 {
        value * 100.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Cell {
        Cell::Text(value.into())
    }

    fn grid() -> Vec<Vec<Cell>> {
        vec![
            vec![
                text("Manufacturer"),
                text(" product description "),
                text("Model #"),
                text("Part Number"),
                text("Cost Price USD"),
                text("DUTY"),
                text("MU"),
            ],
            vec![
                text("Hikvision"),
                text("4MP Dome Camera"),
                text("DS-2CD"),
                Cell::Number(12345.0),
                Cell::Number(52.5),
                Cell::Number(0.2),
                Cell::Empty,
            ],
            vec![Cell::Empty, Cell::Empty, text("ignored")],
            vec![
                Cell::Empty,
                text("Cable"),
                Cell::Empty,
                Cell::Empty,
                text("$1,200.00"),
                text("10%"),
                Cell::Number(25.0),
            ],
        ]
    }

    #[test]
    fn reads_rows_by_header_name() {
        let rows = read_sheet("Cameras", &grid());
        assert_eq!(rows.len(), 2);
        let camera = &rows[0];
        assert_eq!(camera.source, "Cameras!2");
        assert_eq!(camera.name, "4MP Dome Camera");
        assert_eq!(camera.supplier.as_deref(), Some("Hikvision"));
        assert_eq!(camera.part_number.as_deref(), Some("12345"));
        assert_eq!(camera.category.as_deref(), Some("Cameras"));
        assert_eq!(camera.cost, Some(52.5));
        assert!((camera.duty_percent - 20.0).abs() < 1e-9);
        assert_eq!(camera.markup_percent, DEFAULT_MARKUP);
        assert_eq!(camera.unit, DEFAULT_UNIT);
    }

    #[test]
    fn reads_formatted_text_numbers() {
        let cable = &read_sheet("Cameras", &grid())[1];
        assert_eq!(cable.source, "Cameras!4");
        assert_eq!(cable.cost, Some(1200.0));
        assert_eq!(cable.duty_percent, 10.0);
        assert_eq!(cable.markup_percent, 25.0);
        assert_eq!(cable.supplier, None);
    }

    #[test]
    fn sheets_without_a_description_column_are_skipped() {
        let grid = vec![vec![text("Notes")], vec![text("Call supplier")]];
        assert!(read_sheet("Notes", &grid).is_empty());
        assert!(read_sheet("Empty", &[]).is_empty());
    }
}

#[cfg(test)]
mod workbook_tests {
    use super::*;
    use rust_xlsxwriter::Workbook;

    #[test]
    fn reads_every_price_list_sheet_of_a_real_workbook() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prices.xlsx");
        let mut workbook = Workbook::new();
        let cameras = workbook.add_worksheet().set_name("Cameras").unwrap();
        cameras
            .write_row(0, 0, ["Description", "Cost", "Supplier"])
            .unwrap();
        cameras.write_string(1, 0, "Bullet camera").unwrap();
        cameras.write_number(1, 1, 80.0).unwrap();
        cameras.write_string(1, 2, "Acme").unwrap();
        let notes = workbook.add_worksheet().set_name("Notes").unwrap();
        notes
            .write_string(0, 0, "Prices valid until March")
            .unwrap();
        workbook.save(&path).unwrap();

        let rows = read_workbook(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Bullet camera");
        assert_eq!(rows[0].cost, Some(80.0));
        assert_eq!(rows[0].supplier.as_deref(), Some("Acme"));
    }

    #[test]
    fn a_workbook_without_products_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.xlsx");
        let mut workbook = Workbook::new();
        workbook
            .add_worksheet()
            .write_string(0, 0, "Hello")
            .unwrap();
        workbook.save(&path).unwrap();
        assert!(read_workbook(&path).is_err());
    }
}
