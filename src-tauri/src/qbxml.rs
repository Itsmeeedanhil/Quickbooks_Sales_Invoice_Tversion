use crate::{InvoiceData, TransferInventoryData};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeResponse {
    success: bool,
    #[serde(default)]
    error: String,
    #[serde(default)]
    invoices: Vec<InvoiceData>,
    #[serde(default)]
    transfers: Vec<TransferInventoryData>,
}

fn find_qb_bridge_exe() -> Option<PathBuf> {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            let candidates = [
                parent.join("bin").join("QBBridge.exe"),
                parent.join("QBBridge.exe"),
                parent.join("resources").join("bin").join("QBBridge.exe"),
                parent.join("resources").join("QBBridge.exe"),
            ];
            for c in &candidates {
                if c.exists() {
                    return Some(c.clone());
                }
            }
        }
    }

    let manifest_bin = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("bin")
        .join("QBBridge.exe");
    if manifest_bin.exists() {
        return Some(manifest_bin);
    }

    let relative_candidates = [
        PathBuf::from("bin\\QBBridge.exe"),
        PathBuf::from("src-tauri\\bin\\QBBridge.exe"),
        PathBuf::from("QBBridge.exe"),
    ];
    for p in &relative_candidates {
        if p.exists() {
            return Some(p.clone());
        }
    }

    None
}

fn run_qb_bridge(args: &[&str]) -> Result<BridgeResponse, String> {
    let exe_path = find_qb_bridge_exe()
        .ok_or_else(|| "QBBridge.exe not found in src-tauri/bin/.".to_string())?;

    let mut cmd = Command::new(&exe_path);
    cmd.args(args);

    if let Some(bin_dir) = exe_path.parent() {
        cmd.current_dir(bin_dir);
    }

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute QBBridge.exe: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "QBBridge returned empty output. Make sure QuickBooks Desktop is running with a company file open. {}",
            stderr.trim()
        ));
    }

    let parsed: BridgeResponse = serde_json::from_str(&stdout)
        .map_err(|e| format!("Failed to parse QuickBooks response: {} (Raw: {})", e, stdout))?;

    if !parsed.success {
        return Err(if parsed.error.is_empty() {
            "QuickBooks query failed.".to_string()
        } else {
            parsed.error
        });
    }

    Ok(parsed)
}

pub fn reauthorize_quickbooks() -> Result<(), String> {
    run_qb_bridge(&["reauthorize"])?;
    Ok(())
}

pub fn query_invoices_from_qb(
    ref_number: &str,
    client: &str,
    fallback_to_sales_order: bool,
) -> Result<Vec<InvoiceData>, String> {
    let fallback_flag = if fallback_to_sales_order {
        "true"
    } else {
        "false"
    };
    let parsed = run_qb_bridge(&["query_invoice", ref_number.trim(), client, fallback_flag])?;
    Ok(parsed.invoices)
}

pub fn query_transfers_from_qb(ref_number: &str) -> Result<Vec<TransferInventoryData>, String> {
    let parsed = run_qb_bridge(&["query_transfer", ref_number.trim()])?;
    Ok(parsed.transfers)
}
