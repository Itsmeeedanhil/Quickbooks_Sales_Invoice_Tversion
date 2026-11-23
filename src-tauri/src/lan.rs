use crate::{
     execute_get_client_config_local, execute_get_deployment_local,
    execute_get_layout_offsets_local, execute_increment_series_local,
    execute_reset_qb_permission_local, execute_save_history_dr_local,
    execute_save_layout_offsets_local, execute_search_document_local,
    execute_update_ac_no_local, execute_update_series_local, execute_update_signatory_local,
    AppDeploymentConfig, AppState, ClientConfigResponse, DocumentSearchResult, HistoryDRDetails,
    SignatoryData,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Serialize, Deserialize)]
struct LanRpcRequest {
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct LanRpcResponse {
    pub ok: bool,
    pub data: Value,
    pub error: String,
}

/// Detects the primary local LAN IPv4 address of this machine without sending any traffic.
pub fn detect_local_lan_ip() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(local_addr) = socket.local_addr() {
                return local_addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Sends a JSON-RPC request over TCP to the QBSI Host Server on the LAN.
pub fn call_remote_host(
    server_host: &str,
    server_port: u16,
    method: &str,
    params: Value,
    timeout_secs: u64,
) -> Result<Value, String> {
    let host_trimmed = server_host.trim();
    if host_trimmed.is_empty() {
        return Err("Host Server IP address is not configured.".to_string());
    }

    let target = format!("{}:{}", host_trimmed, server_port);
    let addr: SocketAddr = target
        .to_socket_addrs()
        .map_err(|e| format!("Invalid Host Server address '{}': {}", target, e))?
        .next()
        .ok_or_else(|| format!("Could not resolve Host Server address '{}'.", target))?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map_err(|e| {
        format!(
            "Cannot connect to QBSI Host Server at {} ({}). Ensure the Host PC is running QBSI in Host/Server Mode and port {} is allowed.",
            target, e, server_port
        )
    })?;

    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let req = LanRpcRequest {
        method: method.to_string(),
        params,
    };
    let mut payload = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    payload.push('\n');

    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("Failed to send request to Host Server {}: {}", target, e))?;
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("Failed reading response from Host Server {}: {}", target, e))?;

    if line.trim().is_empty() {
        return Err(format!("Empty response from Host Server at {}.", target));
    }

    let resp: LanRpcResponse = serde_json::from_str(line.trim())
        .map_err(|e| format!("Invalid response from Host Server {}: {}", target, e))?;

    if resp.ok {
        Ok(resp.data)
    } else {
        Err(resp.error)
    }
}

/// Ensures the background LAN TCP Listener is running on `port` when `network_mode == "host"`.
pub fn ensure_lan_server_running(state: Arc<AppState>, port: u16) {
    let mut active_port_guard = match state.active_server_port.lock() {
        Ok(g) => g,
        Err(_) => return,
    };

    if *active_port_guard == port && port != 0 {
        // Already listening on this port
        return;
    }

    let bind_addr = format!("0.0.0.0:{}", port);
    match TcpListener::bind(&bind_addr) {
        Ok(listener) => {
            *active_port_guard = port;
            drop(active_port_guard);

            let state_clone = Arc::clone(&state);
            thread::spawn(move || {
                for incoming in listener.incoming() {
                    if let Ok(stream) = incoming {
                        // Check if this port is still the active port
                        if let Ok(curr_port) = state_clone.active_server_port.lock() {
                            if *curr_port != port {
                                break;
                            }
                        }
                        let peer_state = Arc::clone(&state_clone);
                        thread::spawn(move || {
                            handle_lan_client_stream(peer_state, stream);
                        });
                    }
                }
            });
        }
        Err(err) => {
            crate::log_to_file(
                &state.appdata_dir,
                "app_log.txt",
                &format!("Failed to bind QBSI Host Server on {}: {}", bind_addr, err),
            );
        }
    }
}

fn handle_lan_client_stream(state: Arc<AppState>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let cloned_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };

    let mut reader = BufReader::new(cloned_stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }

    let response = match serde_json::from_str::<LanRpcRequest>(line.trim()) {
        Ok(req) => dispatch_rpc_request(&state, req),
        Err(e) => LanRpcResponse {
            ok: false,
            data: Value::Null,
            error: format!("Malformed JSON-RPC request: {}", e),
        },
    };

    if let Ok(mut out) = serde_json::to_string(&response) {
        out.push('\n');
        let _ = stream.write_all(out.as_bytes());
        let _ = stream.flush();
    }
}

fn dispatch_rpc_request(state: &AppState, req: LanRpcRequest) -> LanRpcResponse {
    let res: Result<Value, String> = match req.method.as_str() {
        "ping" => {
            let dep = execute_get_deployment_local(state).unwrap_or(AppDeploymentConfig {
                enabled_clients: vec!["Enclosure".to_string()],
                default_client: "Enclosure".to_string(),
                network_mode: "host".to_string(),
                server_host: detect_local_lan_ip(),
                server_port: 8787,
                local_ip: detect_local_lan_ip(),
            });
            Ok(json!({
                "status": "online",
                "hostIp": detect_local_lan_ip(),
                "enabledClients": dep.enabled_clients,
                "defaultClient": dep.default_client,
            }))
        }
        "get_deployment" => execute_get_deployment_local(state)
            .and_then(|d| serde_json::to_value(d).map_err(|e| e.to_string())),
        "get_client_config" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            execute_get_client_config_local(state, client)
                .and_then(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        }
        "update_series_number" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let series_number = req
                .params
                .get("seriesNumber")
                .and_then(|v| v.as_i64())
                .unwrap_or(1) as i32;
            execute_update_series_local(state, client, series_number).map(|_| json!(true))
        }
        "increment_series_number" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            execute_increment_series_local(state, client).map(|next| json!(next))
        }
        "update_ac_no_and_date" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let ac_no = req
                .params
                .get("acNo")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let date_issued = req
                .params
                .get("dateIssued")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_update_ac_no_local(state, client, ac_no, date_issued).map(|_| json!(true))
        }
        "update_signatory" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let sig_val = req.params.get("signatory").cloned().unwrap_or(Value::Null);
            serde_json::from_value::<SignatoryData>(sig_val)
                .map_err(|e| e.to_string())
                .and_then(|sig| execute_update_signatory_local(state, client, sig))
                .map(|_| json!(true))
        }
        "save_history_dr" => {
            let det_val = req.params.get("details").cloned().unwrap_or(Value::Null);
            serde_json::from_value::<HistoryDRDetails>(det_val)
                .map_err(|e| e.to_string())
                .and_then(|det| execute_save_history_dr_local(state, det))
                .map(|_| json!(true))
        }
        "search_document" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let form_type = req
                .params
                .get("formType")
                .and_then(|v| v.as_str())
                .unwrap_or("Sales Invoice")
                .to_string();
            let ref_number = req
                .params
                .get("refNumber")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_search_document_local(state, client, form_type, ref_number)
                .and_then(|res| serde_json::to_value(res).map_err(|e| e.to_string()))
        }
        "reset_qb_permission" => execute_reset_qb_permission_local(state).map(|msg| json!(msg)),
        "get_layout_offsets" => {
            let layout_key = req
                .params
                .get("layoutKey")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_get_layout_offsets_local(state, layout_key).map(|s| json!(s))
        }
        "save_layout_offsets" => {
            let layout_key = req
                .params
                .get("layoutKey")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let offsets_json = req
                .params
                .get("offsetsJson")
                .and_then(|v| v.as_str())
                .unwrap_or("{}")
                .to_string();
            execute_save_layout_offsets_local(state, layout_key, offsets_json).map(|_| json!(true))
        }
        other => Err(format!("Unsupported RPC method '{}'", other)),
    };

    match res {
        Ok(data) => LanRpcResponse {
            ok: true,
            data,
            error: String::new(),
        },
        Err(error) => LanRpcResponse {
            ok: false,
            data: Value::Null,
            error,
        },
    }
}

// Typed helpers for Client Mode callers
pub fn remote_get_client_config(
    host: &str,
    port: u16,
    client: &str,
) -> Result<ClientConfigResponse, String> {
    let val = call_remote_host(host, port, "get_client_config", json!({ "client": client }), 10)?;
    serde_json::from_value(val).map_err(|e| e.to_string())
}

pub fn remote_search_document(
    host: &str,
    port: u16,
    client: &str,
    form_type: &str,
    ref_number: &str,
) -> Result<DocumentSearchResult, String> {
    let val = call_remote_host(
        host,
        port,
        "search_document",
        json!({
            "client": client,
            "formType": form_type,
            "refNumber": ref_number,
        }),
        30,
    )?;
    let mut res: DocumentSearchResult = serde_json::from_value(val).map_err(|e| e.to_string())?;
    res.source = format!("QuickBooks Host Server ({}:{})", host, port);
    Ok(res)
}
