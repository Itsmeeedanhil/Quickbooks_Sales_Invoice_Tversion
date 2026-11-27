mod lan;
mod qbxml;

use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub appdata_dir: PathBuf,
    pub sqlite_path: PathBuf,
    pub db_mutex: Mutex<()>,
    pub qb_mutex: Mutex<()>,
    pub active_server_port: Mutex<u16>,
    pub last_host_fail_ms: AtomicI64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceLineItem {
    pub quantity: f64,
    pub description: String,
    pub salesrep: String,
    pub item_name: String,
    pub tax: String,
    pub unit_of_measure: String,
    pub expiration_date: String,
    pub sku_code: String,
    pub taxes_name: String,
    pub rate: f64,
    pub amount: f64,
    pub total_amount: f64,
    pub sales_tax_total: f64,
    pub service_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceData {
    pub ref_number: String,
    pub tin_no: String,
    pub customer_name: String,
    pub po_number: String,
    pub dr_no: String,
    pub pwd_no: String,
    pub so_number: String,
    pub business_style: String,
    pub store_code: String,
    pub job_order_no: String,
    pub attention: String,
    pub bill_address1: String,
    pub bill_address2: String,
    pub bill_address3: String,
    pub bill_address4: String,
    pub bill_address5: String,
    pub ship_address1: String,
    pub ship_address2: String,
    pub ship_address3: String,
    pub ship_address4: String,
    pub ship_address5: String,
    pub txn_date: String,
    pub due_date: String,
    pub terms: String,
    pub salesrep: String,
    pub taxes_name: String,
    pub subtotal: f64,
    pub sales_tax_total: f64,
    pub total_amount: f64,
    pub balance_remaining: f64,
    pub line_items: Vec<InvoiceLineItem>,
    pub custom_fields: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TransferInventoryLineData {
    pub item_ref_list_id: String,
    pub quantity_transfer: f64,
    pub sales_price: f64,
    pub item_description: String,
    pub base_unit_name: String,
    pub average_cost: f64,
    pub amount: f64,
    pub site_list_id: String,
    pub site_name: String,
    pub site_description: String,
    pub site_addr1: String,
    pub site_addr2: String,
    pub site_addr3: String,
    pub site_addr4: String,
    pub site_addr5: String,
    pub expiration_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TransferInventoryData {
    pub txn_id: String,
    pub ref_number: String,
    pub txn_date: String,
    pub lines: Vec<TransferInventoryLineData>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SignatoryData {
    pub prepared_by: String,
    pub checked_by: String,
    pub approved_by: String,
    pub cashier_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDRDetails {
    pub ref_number: String,
    pub address: String,
    pub terms: String,
    pub store_code: String,
    pub po_number: String,
    pub tin: String,
    pub business_style: String,
    pub note: String,
    pub customer_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DbStatus {
    pub accdb_connected: bool,
    pub accdb_path: String,
    pub sqlite_path: String,
    pub qbfc_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfigResponse {
    pub client: String,
    pub series_number: i32,
    pub ac_no: String,
    pub date_issued: String,
    pub signatory: SignatoryData,
    pub dr_defaults: HistoryDRDetails,
    pub db_status: DbStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSearchResult {
    pub found: bool,
    pub source: String,
    pub invoices: Vec<InvoiceData>,
    pub transfers: Vec<TransferInventoryData>,
    pub history_dr: Option<HistoryDRDetails>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppDeploymentConfig {
    pub enabled_clients: Vec<String>,
    pub default_client: String,
    pub network_mode: String, // "host" | "client" | "standalone"
    pub server_host: String,
    pub server_port: u16,
    pub local_ip: String,
}

/// Resolves the runtime data directory OUTSIDE `src-tauri/` in development,
/// and inside `%LOCALAPPDATA%\CustomQBSI` when installed on a client PC so
/// database and log writes never fail due to Program Files permissions.
fn resolve_appdata_dir() -> PathBuf {
    if cfg!(debug_assertions) {
        if let Ok(cwd) = std::env::current_dir() {
            if cwd.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
                if let Some(parent) = cwd.parent() {
                    let dir = parent.join("appdata");
                    let _ = fs::create_dir_all(&dir);
                    return dir;
                }
            }
            let dir = cwd.join("appdata");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local_app_data).join("CustomQBSI");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }

    let fallback = PathBuf::from("appdata");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

pub(crate) fn log_to_file(appdata_dir: &Path, file_name: &str, message: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let line = format!("{} - {}\n", timestamp, message);
    let log_path = appdata_dir.join(file_name);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn init_sqlite_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS SeriesNumber (
            Client TEXT PRIMARY KEY,
            Series INTEGER NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS DetailedPermit (
            ID INTEGER PRIMARY KEY AUTOINCREMENT,
            Client TEXT NOT NULL,
            ACNO TEXT NOT NULL DEFAULT '',
            DateIssued TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS Signatory (
            Client TEXT PRIMARY KEY,
            PreparedBy TEXT NOT NULL DEFAULT '',
            CheckedBy TEXT NOT NULL DEFAULT '',
            ApprovedBy TEXT NOT NULL DEFAULT '',
            CashierName TEXT NOT NULL DEFAULT '',
            Address TEXT NOT NULL DEFAULT '',
            Terms TEXT NOT NULL DEFAULT '',
            StoreCode TEXT NOT NULL DEFAULT '',
            PONo TEXT NOT NULL DEFAULT '',
            TINNo TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS HistoryDRDetails (
            RefNumber TEXT PRIMARY KEY,
            Address TEXT NOT NULL DEFAULT '',
            Terms TEXT NOT NULL DEFAULT '',
            StoreCode TEXT NOT NULL DEFAULT '',
            PONumber TEXT NOT NULL DEFAULT '',
            TIN TEXT NOT NULL DEFAULT '',
            BusinessStyle TEXT NOT NULL DEFAULT '',
            Note TEXT NOT NULL DEFAULT '',
            CustomerName TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS ProgrammerConfig (
            Key TEXT PRIMARY KEY,
            Value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS LayoutOffsets (
            LayoutKey TEXT PRIMARY KEY,
            OffsetsJson TEXT NOT NULL DEFAULT '{}'
        );
        ",
    )
    .map_err(|e| e.to_string())?;

    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('enabled_clients', '[\"Enclosure\",\"FP\",\"PBS\",\"NHC\",\"MET\",\"IVP\",\"MEDILIGHT\",\"RAC\"]')",
        [],
    );
    let _ = conn.execute(
        "UPDATE ProgrammerConfig SET Value = '[\"Enclosure\",\"FP\",\"PBS\",\"NHC\",\"MET\",\"IVP\",\"MEDILIGHT\",\"RAC\"]' WHERE Key = 'enabled_clients' AND Value IN ('[\"Enclosure\",\"FP\",\"PBS\",\"NHC\",\"MET\",\"IVP\"]', '[\"Enclosure\",\"FP\",\"PBS\",\"NHC\",\"MET\",\"IVP\",\"MEDILIGHT\"]')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('default_client', 'Enclosure')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('passcode', 'admin1234')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('network_mode', 'host')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('server_host', '127.0.0.1')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO ProgrammerConfig (Key, Value) VALUES ('server_port', '8787')",
        [],
    );

    for client in ["Enclosure", "FP", "PBS", "IVP", "MET", "NHC", "MEDILIGHT", "RAC"] {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO SeriesNumber (Client, Series) VALUES (?1, 1)",
            params![client],
        );
        let _ = conn.execute(
            "INSERT OR IGNORE INTO Signatory (Client) VALUES (?1)",
            params![client],
        );
    }

    Ok(())
}

// ============================================================================
// Local Execution Helpers (Used by Host/Standalone PC and LAN Server Handler)
// ============================================================================

pub(crate) fn read_network_settings(state: &AppState) -> (String, String, u16) {
    let Ok(_guard) = state.db_mutex.lock() else {
        return ("host".to_string(), "127.0.0.1".to_string(), 8787);
    };
    let Ok(conn) = Connection::open(&state.sqlite_path) else {
        return ("host".to_string(), "127.0.0.1".to_string(), 8787);
    };

    let mode: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'network_mode'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "host".to_string());

    let host: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'server_host'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let port_str: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'server_port'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "8787".to_string());

    let port = port_str.parse::<u16>().unwrap_or(8787);
    (mode, host, port)
}

pub(crate) fn execute_get_deployment_local(
    state: &AppState,
) -> Result<AppDeploymentConfig, String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;

    let enabled_json: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'enabled_clients'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| {
            "[\"Enclosure\",\"FP\",\"PBS\",\"NHC\",\"MET\",\"IVP\",\"MEDILIGHT\",\"RAC\"]".to_string()
        });

    let mut enabled_clients: Vec<String> = serde_json::from_str(&enabled_json)
        .unwrap_or_else(|_| vec!["Enclosure".to_string()]);

    if enabled_clients.is_empty() {
        enabled_clients.push("Enclosure".to_string());
    }

    let mut default_client: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'default_client'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| enabled_clients[0].clone());

    if !enabled_clients.contains(&default_client) {
        default_client = enabled_clients[0].clone();
    }

    let network_mode: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'network_mode'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "host".to_string());

    let server_host: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'server_host'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let port_str: String = conn
        .query_row(
            "SELECT Value FROM ProgrammerConfig WHERE Key = 'server_port'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "8787".to_string());
    let server_port = port_str.parse::<u16>().unwrap_or(8787);

    Ok(AppDeploymentConfig {
        enabled_clients,
        default_client,
        network_mode,
        server_host,
        server_port,
        local_ip: lan::detect_local_lan_ip(),
    })
}

pub(crate) fn execute_get_client_config_local(
    state: &AppState,
    client: String,
) -> Result<ClientConfigResponse, String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;

    let series_number: i32 = conn
        .query_row(
            "SELECT Series FROM SeriesNumber WHERE Client = ?1",
            params![client],
            |r| r.get(0),
        )
        .unwrap_or(1);

    let (ac_no, date_issued): (String, String) = conn
        .query_row(
            "SELECT ACNO, DateIssued FROM DetailedPermit WHERE Client = ?1 ORDER BY ID DESC LIMIT 1",
            params![client],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| ("".to_string(), Local::now().format("%Y-%m-%d").to_string()));

    let (signatory, dr_defaults) = conn
        .query_row(
            "SELECT PreparedBy, CheckedBy, ApprovedBy, CashierName, Address, Terms, StoreCode, PONo, TINNo
             FROM Signatory WHERE Client = ?1",
            params![client],
            |r| {
                let sig = SignatoryData {
                    prepared_by: r.get(0).unwrap_or_default(),
                    checked_by: r.get(1).unwrap_or_default(),
                    approved_by: r.get(2).unwrap_or_default(),
                    cashier_name: r.get(3).unwrap_or_default(),
                };
                let dr = HistoryDRDetails {
                    ref_number: "".to_string(),
                    address: r.get(4).unwrap_or_default(),
                    terms: r.get(5).unwrap_or_default(),
                    store_code: r.get(6).unwrap_or_default(),
                    po_number: r.get(7).unwrap_or_default(),
                    tin: r.get(8).unwrap_or_default(),
                    business_style: "".to_string(),
                    note: "".to_string(),
                    customer_name: "".to_string(),
                };
                Ok((sig, dr))
            },
        )
        .unwrap_or_default();

    let db_status = DbStatus {
        accdb_connected: true,
        accdb_path: "Embedded SQLite Settings Store".to_string(),
        sqlite_path: state.sqlite_path.to_string_lossy().to_string(),
        qbfc_available: true,
    };

    Ok(ClientConfigResponse {
        client,
        series_number,
        ac_no,
        date_issued,
        signatory,
        dr_defaults,
        db_status,
    })
}

pub(crate) fn execute_update_series_local(
    state: &AppState,
    client: String,
    series_number: i32,
) -> Result<(), String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO SeriesNumber (Client, Series) VALUES (?1, ?2)",
        params![client, series_number],
    )
    .map_err(|e| e.to_string())?;

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!("Updated series number for {} to {}", client, series_number),
    );
    Ok(())
}

pub(crate) fn execute_increment_series_local(
    state: &AppState,
    client: String,
) -> Result<i32, String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO SeriesNumber (Client, Series) VALUES (?1, 2)
         ON CONFLICT(Client) DO UPDATE SET Series = Series + 1",
        params![client],
    )
    .map_err(|e| e.to_string())?;

    let next: i32 = conn
        .query_row(
            "SELECT Series FROM SeriesNumber WHERE Client = ?1",
            params![client],
            |r| r.get(0),
        )
        .unwrap_or(1);

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!("Atomically incremented series number for {} to {}", client, next),
    );
    Ok(next)
}

pub(crate) fn execute_sync_series_floor_local(
    state: &AppState,
    client: String,
    min_series: i32,
) -> Result<i32, String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO SeriesNumber (Client, Series) VALUES (?1, ?2)
         ON CONFLICT(Client) DO UPDATE SET Series = CASE WHEN Series < ?2 THEN ?2 ELSE Series END",
        params![client, min_series],
    )
    .map_err(|e| e.to_string())?;

    let authoritative: i32 = conn
        .query_row(
            "SELECT Series FROM SeriesNumber WHERE Client = ?1",
            params![client],
            |r| r.get(0),
        )
        .unwrap_or(min_series);

    Ok(authoritative)
}

pub(crate) fn execute_update_ac_no_local(
    state: &AppState,
    client: String,
    ac_no: String,
    date_issued: String,
) -> Result<(), String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO DetailedPermit (Client, ACNO, DateIssued) VALUES (?1, ?2, ?3)",
        params![client, ac_no, date_issued],
    )
    .map_err(|e| e.to_string())?;

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!(
            "Saved BIR Permit / AC No for {}: {} ({})",
            client, ac_no, date_issued
        ),
    );
    Ok(())
}

pub(crate) fn execute_update_signatory_local(
    state: &AppState,
    client: String,
    signatory: SignatoryData,
) -> Result<(), String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE Signatory SET PreparedBy = ?1, CheckedBy = ?2, ApprovedBy = ?3, CashierName = ?4 WHERE Client = ?5",
        params![
            signatory.prepared_by,
            signatory.checked_by,
            signatory.approved_by,
            signatory.cashier_name,
            client
        ],
    )
    .map_err(|e| e.to_string())?;

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!("Updated signatory for {}", client),
    );
    Ok(())
}

pub(crate) fn execute_save_history_dr_local(
    state: &AppState,
    details: HistoryDRDetails,
) -> Result<(), String> {
    if details.ref_number.trim().is_empty() {
        return Err("Reference number is required.".to_string());
    }
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO HistoryDRDetails (RefNumber, Address, Terms, StoreCode, PONumber, TIN, BusinessStyle, Note, CustomerName)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            details.ref_number.trim(),
            details.address,
            details.terms,
            details.store_code,
            details.po_number,
            details.tin,
            details.business_style,
            details.note,
            details.customer_name
        ],
    )
    .map_err(|e| e.to_string())?;

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!("Saved HistoryDRDetails for RefNumber {}", details.ref_number),
    );
    Ok(())
}

fn query_history_dr_sqlite(conn: &Connection, ref_number: &str) -> Option<HistoryDRDetails> {
    conn.query_row(
        "SELECT RefNumber, Address, Terms, StoreCode, PONumber, TIN, BusinessStyle, Note, CustomerName
         FROM HistoryDRDetails WHERE LOWER(RefNumber) = LOWER(?1)",
        params![ref_number],
        |r| {
            Ok(HistoryDRDetails {
                ref_number: r.get(0).unwrap_or_default(),
                address: r.get(1).unwrap_or_default(),
                terms: r.get(2).unwrap_or_default(),
                store_code: r.get(3).unwrap_or_default(),
                po_number: r.get(4).unwrap_or_default(),
                tin: r.get(5).unwrap_or_default(),
                business_style: r.get(6).unwrap_or_default(),
                note: r.get(7).unwrap_or_default(),
                customer_name: r.get(8).unwrap_or_default(),
            })
        },
    )
    .ok()
}

pub(crate) fn execute_search_document_local(
    state: &AppState,
    client: String,
    form_type: String,
    ref_number: String,
) -> Result<DocumentSearchResult, String> {
    let ref_trimmed = ref_number.trim().to_string();
    if ref_trimmed.is_empty() {
        return Err("Please enter a reference number.".to_string());
    }

    let history_dr = {
        let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
        let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;
        query_history_dr_sqlite(&conn, &ref_trimmed)
    };

    log_to_file(
        &state.appdata_dir,
        "datasync_log.txt",
        &format!(
            "QBSDK Live Query: client={} form={} RefNumber={}",
            client, form_type, ref_trimmed
        ),
    );

    // Serialize QuickBooks COM calls so concurrent multi-user requests never collide
    let _qb_lock = state.qb_mutex.lock().map_err(|e| e.to_string())?;

    let is_transfer_query = client == "NHC" && form_type == "Delivery Receipt";
    let mut invoices: Vec<InvoiceData> = Vec::new();
    let mut transfers: Vec<TransferInventoryData> = Vec::new();

    if is_transfer_query {
        transfers = qbxml::query_transfers_from_qb(&ref_trimmed).map_err(|err| {
            log_to_file(
                &state.appdata_dir,
                "datasync_log.txt",
                &format!("QBSDK Error for RefNumber {}: {}", ref_trimmed, err),
            );
            format!("QuickBooks SDK Error: {}", err)
        })?;
    } else {
        invoices = qbxml::query_invoices_from_qb(&ref_trimmed, &client).map_err(|err| {
            log_to_file(
                &state.appdata_dir,
                "datasync_log.txt",
                &format!("QBSDK Error for RefNumber {}: {}", ref_trimmed, err),
            );
            format!("QuickBooks SDK Error: {}", err)
        })?;

        if invoices.is_empty() && (client == "MET" || client == "RAC") {
            invoices = qbxml::query_sales_orders_from_qb(&ref_trimmed).map_err(|err| {
                log_to_file(
                    &state.appdata_dir,
                    "datasync_log.txt",
                    &format!("QBSDK SO Error for RefNumber {}: {}", ref_trimmed, err),
                );
                format!("QuickBooks SDK Error: {}", err)
            })?;
        }
    }

    let found = if is_transfer_query {
        !transfers.is_empty()
    } else {
        !invoices.is_empty()
    };

    let message = if found {
        format!(
            "Loaded {} (Ref #{}) from live QuickBooks Desktop via QBSDK.",
            form_type, ref_trimmed
        )
    } else {
        format!(
            "No {} found in QuickBooks for reference number '{}'.",
            form_type, ref_trimmed
        )
    };

    log_to_file(&state.appdata_dir, "datasync_log.txt", &message);

    Ok(DocumentSearchResult {
        found,
        source: "QuickBooks Desktop Live (QBSDK)".to_string(),
        invoices,
        transfers,
        history_dr,
        message,
    })
}

pub(crate) fn execute_reset_qb_permission_local(state: &AppState) -> Result<String, String> {
    let _qb_lock = state.qb_mutex.lock().map_err(|e| e.to_string())?;
    qbxml::reauthorize_quickbooks().map_err(|e| format!("Reauthorization Error: {}", e))?;
    Ok("If no popup appeared, remove the app manually in QuickBooks → Preferences → Integrated Applications.".to_string())
}

pub(crate) fn execute_get_layout_offsets_local(
    state: &AppState,
    layout_key: String,
) -> Result<String, String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;

    let json: String = conn
        .query_row(
            "SELECT OffsetsJson FROM LayoutOffsets WHERE LayoutKey = ?1",
            params![layout_key],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "{}".to_string());

    Ok(json)
}

pub(crate) fn execute_save_layout_offsets_local(
    state: &AppState,
    layout_key: String,
    offsets_json: String,
) -> Result<(), String> {
    let _guard = state.db_mutex.lock().map_err(|e| e.to_string())?;
    let conn = Connection::open(&state.sqlite_path).map_err(|e| e.to_string())?;

    conn.execute(
        "INSERT OR REPLACE INTO LayoutOffsets (LayoutKey, OffsetsJson) VALUES (?1, ?2)",
        params![layout_key, offsets_json],
    )
    .map_err(|e| e.to_string())?;

    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!("Saved layout offsets for {}", layout_key),
    );
    Ok(())
}

// ============================================================================
// Auto-Find Host & Failover Helpers for Client Workstations
// ============================================================================

fn persist_discovered_host(state: &AppState, info: &lan::DiscoveredHostInfo) {
    if let Ok(_guard) = state.db_mutex.lock() {
        if let Ok(conn) = Connection::open(&state.sqlite_path) {
            let _ = conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('server_host', ?1)",
                params![info.host_ip],
            );
            let _ = conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('server_port', ?1)",
                params![info.port.to_string()],
            );
            if !info.enabled_clients.is_empty() {
                if let Ok(enabled_json) = serde_json::to_string(&info.enabled_clients) {
                    let _ = conn.execute(
                        "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('enabled_clients', ?1)",
                        params![enabled_json],
                    );
                }
            }
            if !info.default_client.is_empty() {
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('default_client', ?1)",
                    params![info.default_client],
                );
            }
        }
    }
    log_to_file(
        &state.appdata_dir,
        "app_log.txt",
        &format!(
            "Auto-discovered QBSI Host Server on LAN at {}:{} (Client: {})",
            info.host_ip, info.port, info.default_client
        ),
    );
}

fn call_remote_with_autofind(
    state: &AppState,
    host: &str,
    port: u16,
    method: &str,
    params: serde_json::Value,
    timeout_secs: u64,
) -> Result<(serde_json::Value, String, u16), String> {
    let now_ms = Local::now().timestamp_millis();
    let last_fail = state.last_host_fail_ms.load(Ordering::Relaxed);
    if last_fail > 0 && (now_ms - last_fail) < 3500 {
        return Err(format!(
            "Host Server at {}:{} is temporarily unreachable.",
            host, port
        ));
    }

    match lan::call_remote_host(host, port, method, params.clone(), timeout_secs) {
        Ok(val) => {
            state.last_host_fail_ms.store(0, Ordering::Relaxed);
            Ok((val, host.to_string(), port))
        }
        Err(first_err) => {
            // Host IP may have changed on the router (DHCP). Attempt fast UDP LAN discovery (~300ms):
            if let Some(found) = lan::discover_host_via_udp_fast(port) {
                persist_discovered_host(state, &found);
                if let Ok(retry_val) = lan::call_remote_host(
                    &found.host_ip,
                    found.port,
                    method,
                    params,
                    timeout_secs,
                ) {
                    state.last_host_fail_ms.store(0, Ordering::Relaxed);
                    return Ok((retry_val, found.host_ip, found.port));
                }
            }
            state
                .last_host_fail_ms
                .store(Local::now().timestamp_millis(), Ordering::Relaxed);
            Err(first_err)
        }
    }
}

// ============================================================================
// Tauri Commands (All async on background pool so UI thread never blocks)
// ============================================================================

#[tauri::command]
async fn get_client_config(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
) -> Result<ClientConfigResponse, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let local_cfg = execute_get_client_config_local(&state_arc, client.clone())?;
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            if local_cfg.series_number > 1 {
                let _ = call_remote_with_autofind(
                    &state_arc,
                    &host,
                    port,
                    "sync_series_floor",
                    json!({ "client": client, "minSeries": local_cfg.series_number }),
                    4,
                );
            }

            if let Ok((val, active_host, active_port)) = call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "get_client_config",
                json!({ "client": client }),
                6,
            ) {
                if let Ok(mut cfg) = serde_json::from_value::<ClientConfigResponse>(val) {
                    let _ =
                        execute_update_series_local(&state_arc, client.clone(), cfg.series_number);
                    cfg.db_status.accdb_path =
                        format!("Connected to Host Server ({}:{})", active_host, active_port);
                    return Ok(cfg);
                }
            }
            let mut fallback = local_cfg;
            fallback.db_status.accdb_path =
                format!("Host Server Offline ({}:{}) — Local Fallback Active", host, port);
            return Ok(fallback);
        }
        Ok(local_cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_series_number(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
    series_number: i32,
) -> Result<(), String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = execute_update_series_local(&state_arc, client.clone(), series_number);
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            let _ = call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "update_series_number",
                json!({ "client": client, "seriesNumber": series_number }),
                8,
            );
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn increment_series_number(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
) -> Result<i32, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            if let Ok((val, _, _)) = call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "increment_series_number",
                json!({ "client": client }),
                8,
            ) {
                let next = val.as_i64().unwrap_or(1) as i32;
                let _ = execute_update_series_local(&state_arc, client, next);
                return Ok(next);
            }
        }
        execute_increment_series_local(&state_arc, client)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_ac_no_and_date(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
    ac_no: String,
    date_issued: String,
) -> Result<(), String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "update_ac_no_and_date",
                json!({ "client": client, "acNo": ac_no, "dateIssued": date_issued }),
                8,
            )?;
            return Ok(());
        }
        execute_update_ac_no_local(&state_arc, client, ac_no, date_issued)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_signatory(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
    signatory: SignatoryData,
) -> Result<(), String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "update_signatory",
                json!({ "client": client, "signatory": signatory }),
                8,
            )?;
            return Ok(());
        }
        execute_update_signatory_local(&state_arc, client, signatory)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_history_dr(
    state: tauri::State<'_, Arc<AppState>>,
    details: HistoryDRDetails,
) -> Result<(), String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "save_history_dr",
                json!({ "details": details }),
                8,
            )?;
            return Ok(());
        }
        execute_save_history_dr_local(&state_arc, details)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn search_document(
    state: tauri::State<'_, Arc<AppState>>,
    client: String,
    form_type: String,
    ref_number: String,
) -> Result<DocumentSearchResult, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            match call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "search_document",
                json!({
                    "client": client,
                    "formType": form_type,
                    "refNumber": ref_number,
                }),
                30,
            ) {
                Ok((val, active_host, active_port)) => {
                    let mut res: DocumentSearchResult =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    res.source =
                        format!("QuickBooks Host Server ({}:{})", active_host, active_port);
                    return Ok(res);
                }
                Err(host_err) => {
                    // If Host Server is offline, try local QuickBooks Desktop fallback if installed on this workstation
                    if let Ok(mut local_res) = execute_search_document_local(
                        &state_arc,
                        client.clone(),
                        form_type.clone(),
                        ref_number.clone(),
                    ) {
                        local_res.source =
                            "Local QuickBooks Fallback (Host Offline — Auto-Syncs on Reconnect)"
                                .to_string();
                        return Ok(local_res);
                    }
                    return Err(host_err);
                }
            }
        }
        execute_search_document_local(&state_arc, client, form_type, ref_number)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reset_qb_permission(state: tauri::State<'_, Arc<AppState>>) -> Result<String, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            let (val, _, _) = call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "reset_qb_permission",
                json!({}),
                20,
            )?;
            return Ok(val.as_str().unwrap_or("Completed on Host Server.").to_string());
        }
        execute_reset_qb_permission_local(&state_arc)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_app_deployment_config(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<AppDeploymentConfig, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let mut cfg = execute_get_deployment_local(&state_arc)?;
        if cfg.network_mode == "client" {
            if let Ok((remote_val, active_host, active_port)) = call_remote_with_autofind(
                &state_arc,
                &cfg.server_host,
                cfg.server_port,
                "get_deployment",
                json!({}),
                3,
            ) {
                cfg.server_host = active_host;
                cfg.server_port = active_port;
                if let Ok(remote_cfg) = serde_json::from_value::<AppDeploymentConfig>(remote_val) {
                    if !remote_cfg.enabled_clients.is_empty() {
                        cfg.enabled_clients = remote_cfg.enabled_clients;
                        cfg.default_client = remote_cfg.default_client;
                    }
                }
            }
        }
        Ok(cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn verify_programmer_passcode(
    state: tauri::State<'_, Arc<AppState>>,
    passcode: String,
) -> Result<bool, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state_arc.db_mutex.lock().map_err(|e| e.to_string())?;
        let conn = Connection::open(&state_arc.sqlite_path).map_err(|e| e.to_string())?;

        let saved: String = conn
            .query_row(
                "SELECT Value FROM ProgrammerConfig WHERE Key = 'passcode'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "admin1234".to_string());

        Ok(passcode == saved)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn save_app_deployment_config(
    state: tauri::State<'_, Arc<AppState>>,
    passcode: String,
    enabled_clients: Vec<String>,
    default_client: String,
    network_mode: String,
    server_host: String,
    server_port: u16,
    new_passcode: Option<String>,
) -> Result<AppDeploymentConfig, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if enabled_clients.is_empty() {
            return Err("At least one client must remain enabled.".to_string());
        }

        let valid_mode = match network_mode.as_str() {
            "host" | "client" | "standalone" => network_mode.clone(),
            _ => "host".to_string(),
        };
        let clean_host = if server_host.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            server_host.trim().to_string()
        };
        let clean_port = if server_port == 0 { 8787 } else { server_port };

        let mut final_enabled = enabled_clients;
        let mut final_default = default_client;

        {
            let _guard = state_arc.db_mutex.lock().map_err(|e| e.to_string())?;
            let conn = Connection::open(&state_arc.sqlite_path).map_err(|e| e.to_string())?;

            let saved_passcode: String = conn
                .query_row(
                    "SELECT Value FROM ProgrammerConfig WHERE Key = 'passcode'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| "admin1234".to_string());

            if passcode != saved_passcode {
                return Err("Invalid programmer passcode.".to_string());
            }

            if !final_enabled.contains(&final_default) {
                final_default = final_enabled[0].clone();
            }

            let enabled_json = serde_json::to_string(&final_enabled).map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('enabled_clients', ?1)",
                params![enabled_json],
            )
            .map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('default_client', ?1)",
                params![final_default],
            )
            .map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('network_mode', ?1)",
                params![valid_mode],
            )
            .map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('server_host', ?1)",
                params![clean_host],
            )
            .map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('server_port', ?1)",
                params![clean_port.to_string()],
            )
            .map_err(|e| e.to_string())?;

            if let Some(np) = new_passcode {
                let trimmed = np.trim();
                if !trimmed.is_empty() {
                    conn.execute(
                        "INSERT OR REPLACE INTO ProgrammerConfig (Key, Value) VALUES ('passcode', ?1)",
                        params![trimmed],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }

        state_arc.last_host_fail_ms.store(0, Ordering::Relaxed);

        if valid_mode == "host" {
            lan::ensure_lan_server_running(Arc::clone(&state_arc), clean_port);
        } else if valid_mode == "client" {
            if let Ok(mut p) = state_arc.active_server_port.lock() {
                *p = 0;
            }
            if let Ok(remote_val) =
                lan::call_remote_host(&clean_host, clean_port, "get_deployment", json!({}), 3)
            {
                if let Ok(remote_cfg) = serde_json::from_value::<AppDeploymentConfig>(remote_val) {
                    if !remote_cfg.enabled_clients.is_empty() {
                        final_enabled = remote_cfg.enabled_clients;
                        final_default = remote_cfg.default_client;
                    }
                }
            }
        } else if let Ok(mut p) = state_arc.active_server_port.lock() {
            *p = 0;
        }

        log_to_file(
            &state_arc.appdata_dir,
            "app_log.txt",
            &format!(
                "Programmer updated mode={}, host={}:{}, enabled_clients={:?}, default_client={}",
                valid_mode, clean_host, clean_port, final_enabled, final_default
            ),
        );

        Ok(AppDeploymentConfig {
            enabled_clients: final_enabled,
            default_client: final_default,
            network_mode: valid_mode,
            server_host: clean_host,
            server_port: clean_port,
            local_ip: lan::detect_local_lan_ip(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn test_lan_connection(server_host: String, server_port: u16) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let val = lan::call_remote_host(&server_host, server_port, "ping", json!({}), 3)?;
        let default_client = val
            .get("defaultClient")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown");
        Ok(format!(
            "Connected to QBSI Host Server at {}:{} (Active Client: {})",
            server_host.trim(),
            server_port,
            default_client
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn auto_find_lan_host(
    state: tauri::State<'_, Arc<AppState>>,
    preferred_port: u16,
    save_for_client: bool,
) -> Result<lan::DiscoveredHostInfo, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let found = lan::discover_host_on_lan(preferred_port)?;
        state_arc.last_host_fail_ms.store(0, Ordering::Relaxed);
        if save_for_client {
            persist_discovered_host(&state_arc, &found);
        }
        Ok(found)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_layout_offsets(
    state: tauri::State<'_, Arc<AppState>>,
    layout_key: String,
) -> Result<String, String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            if let Ok((val, _, _)) = call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "get_layout_offsets",
                json!({ "layoutKey": layout_key }),
                4,
            ) {
                if let Some(s) = val.as_str() {
                    return Ok(s.to_string());
                }
            }
        }
        execute_get_layout_offsets_local(&state_arc, layout_key)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_layout_offsets(
    state: tauri::State<'_, Arc<AppState>>,
    layout_key: String,
    offsets_json: String,
) -> Result<(), String> {
    let state_arc = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mode, host, port) = read_network_settings(&state_arc);
        if mode == "client" {
            call_remote_with_autofind(
                &state_arc,
                &host,
                port,
                "save_layout_offsets",
                json!({ "layoutKey": layout_key, "offsetsJson": offsets_json }),
                8,
            )?;
            return Ok(());
        }
        execute_save_layout_offsets_local(&state_arc, layout_key, offsets_json)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::Manager;

    let appdata_dir = resolve_appdata_dir();
    let sqlite_path = appdata_dir.join("qbsi_settings.sqlite");

    if let Ok(conn) = Connection::open(&sqlite_path) {
        let _ = init_sqlite_schema(&conn);
    }

    let app_state = Arc::new(AppState {
        appdata_dir,
        sqlite_path,
        db_mutex: Mutex::new(()),
        qb_mutex: Mutex::new(()),
        active_server_port: Mutex::new(0),
        last_host_fail_ms: AtomicI64::new(0),
    });

    // Start LAN TCP Host Server if configured in "host" mode
    let (mode, _host, port) = read_network_settings(&app_state);
    if mode == "host" {
        lan::ensure_lan_server_running(Arc::clone(&app_state), port);
    }

    let state_for_close = Arc::clone(&app_state);

    tauri::Builder::default()
        .manage(app_state)
        .setup(|app| {
            let open_item = MenuItem::with_id(app, "open", "Open QBSI Window", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(
                app,
                "quit",
                "Exit QBSI Completely (Stops Host Server)",
                true,
                None::<&str>,
            )?;
            let menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("QBSI — QuickBooks Sales Invoice (Host Server Active)")
                .on_menu_event(|app_handle, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(w) = app_handle.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => {
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app_handle = tray.app_handle();
                        if let Some(w) = app_handle.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app);
            Ok(())
        })
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let (curr_mode, _, _) = read_network_settings(&state_for_close);
                if curr_mode == "host" {
                    // Keep Host Server alive in the Windows System Tray when X is clicked
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_client_config,
            update_series_number,
            increment_series_number,
            update_ac_no_and_date,
            update_signatory,
            save_history_dr,
            search_document,
            reset_qb_permission,
            get_app_deployment_config,
            verify_programmer_passcode,
            save_app_deployment_config,
            test_lan_connection,
            auto_find_lan_host,
            get_layout_offsets,
            save_layout_offsets,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
